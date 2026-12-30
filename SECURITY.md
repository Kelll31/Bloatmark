# Security and privacy

No public vulnerability inbox is configured. Use an owner-approved confidential channel. In a public discussion share only a minimal description, affected version and reproduction using invented values. Do not send secrets, guest disk images, binaries, unredacted logs or live registry data.

## Boundaries

- Treat installers, recipes, guest output and UI text as untrusted. Never execute submitted commands or run a pull request on a privileged lab runner. Only explicitly authorized, pinned artifacts belong on an isolated guest. Do not use the daily workstation for installation tests.
- The lab uses a dedicated offline host configuration. Review the VM and checkpoint identifiers, ownership marker, clean image, network, interactive account and payload digests. Exclude real accounts, secrets, signing material, host file shares and shared clipboard. Do not disable normal endpoint protection.
- Use private directories on a local disk with user-restricted permissions. This prototype relies on inherited permissions. It does not encrypt the database or raw evidence. Store results outside cloud-synced folders. Retain the original evidence for the audit period and remove only the project-owned copy after review.
- Keep package sources, payloads, local reports, database and raw logs private. Generate new public trees with the dedicated exporter. Review all outputs, including metadata and names. Publication, signing and deployment are separate actions.
- A content digest detects a change relative to a trusted reference. It does not authenticate the publisher. A local verification matrix can be modified by a party controlling the local store. Do not treat it as a laboratory attestation. Bloatmark never assigns a verified public badge in this build.
- In case of unexpected behavior, stop new jobs, preserve the lease and journal and isolate the guest. Do not blindly retry an installation or restore a machine selected only by name. Follow [lab recovery](docs/LAB.md).
