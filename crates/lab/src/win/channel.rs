//! One bounded message in either direction, on a host-to-guest Hyper-V
//! socket. There is no IP fallback, command string or file upload endpoint.
use crate::{
    Reply, Result, Segment,
    evidence::{Binding, Evidence, MAX_EVIDENCE, guid},
    incomplete, invalid, unavailable,
};
use serde::{Deserialize, Serialize};
use std::io;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};
use windows_sys::Win32::Networking::WinSock::*;
use windows_sys::Win32::System::Hypervisor::{HV_GUID_PARENT, HV_PROTOCOL_RAW, SOCKADDR_HV};
use windows_sys::core::GUID;

const SERVICE_ID: GUID = GUID::from_u128(0x73baff9f_5fd1_4dc5_9cfb_4a68e9198b5c);

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    pub binding: Binding,
    pub segment: Segment,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "response", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Response {
    Restart {
        nonce: String,
        next: Segment,
    },
    Finished {
        evidence: Box<Evidence>,
    },
    Failed {
        code: u8,
        phase: String,
        reason: String,
        installer_exit_code: Option<i32>,
    },
}

struct Winsock;
impl Winsock {
    fn new() -> Result<Self> {
        let mut data = WSADATA::default();
        // SAFETY: data is the SDK's writable WSADATA for the host ABI.
        // Each successful initialization is paired with cleanup in Drop.
        if unsafe { WSAStartup(0x0202, &mut data) } != 0 {
            return Err(unavailable("Winsock initialization failed"));
        }
        Ok(Self)
    }
}
impl Drop for Winsock {
    fn drop(&mut self) {
        // SAFETY: borrowed sockets drop before this owner.
        unsafe {
            WSACleanup();
        }
    }
}

struct Socket<'a> {
    raw: SOCKET,
    _owner: &'a Winsock,
}
impl Drop for Socket<'_> {
    fn drop(&mut self) {
        // SAFETY: successful WSASocketW / accept transferred ownership.
        unsafe {
            closesocket(self.raw);
        }
    }
}

fn last_error() -> io::Error {
    // SAFETY: read Winsock's thread-local error immediately after failure.
    io::Error::from_raw_os_error(unsafe { WSAGetLastError() })
}
fn address(vm: GUID) -> SOCKADDR_HV {
    SOCKADDR_HV {
        Family: AF_HYPERV,
        Reserved: 0,
        VmId: vm,
        ServiceId: SERVICE_ID,
    }
}

fn check_wait(deadline: Instant, cancelled: impl Fn() -> bool) -> Result<()> {
    if cancelled() {
        return Err(incomplete("cancelled while waiting for the guest"));
    }
    if Instant::now() >= deadline {
        return Err(incomplete("guest transport deadline exceeded"));
    }
    Ok(())
}

impl<'a> Socket<'a> {
    fn new(owner: &'a Winsock) -> Result<Self> {
        // SAFETY: no protocol-info buffer is supplied. The socket is never
        // inherited by the fixture and is closed on every error after creation.
        let raw = unsafe {
            WSASocketW(
                i32::from(AF_HYPERV),
                SOCK_STREAM,
                HV_PROTOCOL_RAW as i32,
                null(),
                0,
                WSA_FLAG_OVERLAPPED | WSA_FLAG_NO_HANDLE_INHERIT,
            )
        };
        if raw == INVALID_SOCKET {
            return Err(unavailable("Hyper-V socket provider unavailable"));
        }
        Self::from_socket(owner, raw)
    }
    fn from_socket(owner: &'a Winsock, raw: SOCKET) -> Result<Self> {
        let channel = Self { raw, _owner: owner };
        let mut on = 1;
        // SAFETY: a live socket and synchronous u32 flag. Timeouts are
        // enforced with monotonic deadlines, including short reads.
        if unsafe { ioctlsocket(raw, FIONBIO, &mut on) } != 0 {
            return Err(last_error().into());
        }
        Ok(channel)
    }
    fn accept_parent(&self, deadline: Instant) -> Result<Socket<'a>> {
        let addr = address(HV_GUID_PARENT);
        // SAFETY: pass the actual Hyper-V address size, not IPv4's.
        // Binding PARENT restricts the guest listener to the parent partition.
        if unsafe {
            bind(
                self.raw,
                std::ptr::addr_of!(addr).cast(),
                size_of::<SOCKADDR_HV>() as i32,
            )
        } != 0
            || unsafe { listen(self.raw, 1) } != 0
        {
            return Err(last_error().into());
        }
        loop {
            check_wait(deadline, || false)?;
            // SAFETY: peer address not requested. An accepted descriptor
            // has separate ownership from the listener.
            let raw = unsafe { accept(self.raw, null_mut(), null_mut()) };
            if raw != INVALID_SOCKET {
                return Socket::from_socket(self._owner, raw);
            }
            let error = last_error();
            if error.raw_os_error() != Some(WSAEWOULDBLOCK) {
                return Err(error.into());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    fn connect_vm(
        owner: &'a Winsock,
        vm_id: &str,
        deadline: Instant,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Self> {
        if !guid(vm_id) {
            return Err(invalid("invalid Hyper-V VM identifier"));
        }
        let vm = GUID::from_u128(
            u128::from_str_radix(&vm_id.replace('-', ""), 16)
                .map_err(|_| invalid("invalid VM GUID"))?,
        );
        let addr = address(vm);
        loop {
            check_wait(deadline, cancelled)?;
            let socket = Self::new(owner)?;
            // SAFETY: stack address outlives connect. Retry only connection
            // establishment. A partially sent job is never sent again.
            let rc = unsafe {
                connect(
                    socket.raw,
                    std::ptr::addr_of!(addr).cast(),
                    size_of::<SOCKADDR_HV>() as i32,
                )
            };
            if rc == 0 {
                return Ok(socket);
            }
            if last_error().raw_os_error() == Some(WSAEWOULDBLOCK) {
                loop {
                    check_wait(deadline, cancelled)?;
                    let mut poll = WSAPOLLFD {
                        fd: socket.raw,
                        events: POLLWRNORM,
                        revents: 0,
                    };
                    // SAFETY: a one-element poll array; do not retain pointers
                    // across this synchronous, bounded poll.
                    let n = unsafe { WSAPoll(&mut poll, 1, 200) };
                    if n == 0 {
                        continue;
                    }
                    if n < 0 {
                        break;
                    }
                    let mut code = 0i32;
                    let mut size = size_of::<i32>() as i32;
                    // SAFETY: SO_ERROR is an i32-sized output option.
                    if unsafe {
                        getsockopt(
                            socket.raw,
                            SOL_SOCKET,
                            SO_ERROR,
                            std::ptr::addr_of_mut!(code).cast(),
                            &mut size,
                        )
                    } == 0
                        && code == 0
                        && poll.revents & POLLWRNORM != 0
                    {
                        return Ok(socket);
                    }
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(300));
        }
    }

    fn transfer(
        &self,
        mut data: &mut [u8],
        sending: bool,
        deadline: Instant,
        cancelled: &impl Fn() -> bool,
    ) -> Result<()> {
        while !data.is_empty() {
            check_wait(deadline, cancelled)?;
            let len = data.len().min(64 * 1024) as i32;
            // SAFETY: send borrows the initialized slice and recv writes up
            // to its bounded length. Both operations are non-overlapped.
            let count = unsafe {
                if sending {
                    send(self.raw, data.as_ptr(), len, 0)
                } else {
                    recv(self.raw, data.as_mut_ptr(), len, 0)
                }
            };
            if count == 0 {
                return Err(incomplete("guest connection lost"));
            }
            if count < 0 {
                if last_error().raw_os_error() != Some(WSAEWOULDBLOCK) {
                    return Err(incomplete("guest communication failed"));
                }
                std::thread::sleep(Duration::from_millis(100));
            } else {
                data = &mut data[count as usize..];
            }
        }
        Ok(())
    }
    fn send<T: Serialize>(&self, payload: &T, limit: u64, deadline: Instant) -> Result<()> {
        let mut message = serde_json::to_vec(payload)?;
        if message.len() as u64 > limit {
            return Err(invalid("outgoing message too large"));
        }
        self.transfer(
            &mut (message.len() as u32).to_le_bytes(),
            true,
            deadline,
            &|| false,
        )?;
        self.transfer(&mut message, true, deadline, &|| false)
    }
    fn receive<T: serde::de::DeserializeOwned>(
        &self,
        limit: u64,
        deadline: Instant,
        cancelled: &impl Fn() -> bool,
    ) -> Result<T> {
        let mut header = [0; 4];
        self.transfer(&mut header, false, deadline, cancelled)?;
        let len = u32::from_le_bytes(header);
        if len == 0 || u64::from(len) > limit {
            return Err(invalid("guest message outside size limit"));
        }
        let mut message = vec![0; len as usize];
        self.transfer(&mut message, false, deadline, cancelled)?;
        Ok(serde_json::from_slice(&message)?)
    }
}

pub(super) fn exchange(
    request: Request,
    deadline: Instant,
    cancelled: impl Fn() -> bool,
) -> Result<Reply> {
    let owner = Winsock::new()?;
    let connect_deadline = deadline.min(Instant::now() + Duration::from_secs(300));
    let channel = Socket::connect_vm(&owner, &request.binding.vm_id, connect_deadline, &cancelled)?;
    channel.send(&request, 65536, connect_deadline)?;
    let response: Response = channel.receive(MAX_EVIDENCE, deadline, &cancelled)?;
    match response {
        Response::Restart { nonce, next } if nonce == request.binding.nonce => {
            Ok(Reply::Restart(next))
        }
        Response::Finished { evidence }
            if serde_json::to_vec(&evidence.binding)? == serde_json::to_vec(&request.binding)? =>
        {
            Ok(Reply::Finished(serde_json::to_vec(&evidence)?))
        }
        Response::Failed {
            code,
            phase,
            reason,
            installer_exit_code,
        } if (crate::config::PHASES.contains(&phase.as_str()) || phase == "agent")
            && matches!(
                reason.as_str(),
                "io_error"
                    | "invalid_document"
                    | "missing_prerequisite"
                    | "noisy_baseline"
                    | "timeout"
                    | "cancelled"
                    | "connection_lost"
                    | "incomplete"
                    | "installer_exit"
            ) =>
        {
            Err(crate::LabError::Guest {
                phase,
                reason,
                guest_code: code,
                installer_exit_code,
            })
        }
        _ => Err(incomplete("guest nonce or binding mismatch")),
    }
}

pub(super) fn serve_once(handler: impl FnOnce(Request) -> Result<Response>) -> Result<()> {
    let owner = Winsock::new()?;
    let listener = Socket::new(&owner)?;
    let channel = listener.accept_parent(Instant::now() + Duration::from_secs(300))?;
    let request = channel.receive(65536, Instant::now() + Duration::from_secs(30), &|| false)?;
    let outcome = handler(request);
    let failure;
    let response = match &outcome {
        Ok(reply) => reply,
        Err(error) => {
            let (phase, code, installer_exit_code) = match error {
                crate::LabError::Guest {
                    phase,
                    guest_code,
                    installer_exit_code,
                    ..
                } => (phase.clone(), *guest_code, *installer_exit_code),
                _ => ("agent".into(), error.code(), None),
            };
            failure = Response::Failed {
                code,
                phase,
                reason: error.reason().into(),
                installer_exit_code,
            };
            &failure
        }
    };
    channel.send(
        response,
        MAX_EVIDENCE,
        Instant::now() + Duration::from_secs(30),
    )?;
    outcome.map(|_| ())
}
