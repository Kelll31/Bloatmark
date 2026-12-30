# lab-v1 · counting resources

The built-in [7-Zip comparison](7ZIP.md) uses a separate pilot method. This document describes the controlled lab-v1 procedure.

A series is tied to one artifact SHA-256, one scenario and one environment. Each trial has a distinct control. Compare only matching image, host, VM profile, OS, collector, scenario, architecture, installation scope, channel, login, network, coverage and method. The current allowlist has one lab product. Cross-product equivalence is pending a common category recipe.

## Timeline

Prepare an isolated VM. Observe a quiet baseline, then capture S0. S1 follows installation, S2 follows the first launch, S3 follows normal close, S4 follows login, S5 follows uninstall and S6 follows stabilization. The idle and closed windows each use 30 seconds to settle followed by 120 one-second observations. The control follows the same schedule without installing the application. A registration only proves configuration. A separate event is required to establish actual startup.

## Units and coverage

- Download is the length of the offline artifact. Installed space compares the allocated bytes in the covered program roots at S0 and S1. Logical file lengths and whole-volume drift are separate. A [volume and file identifier](https://learn.microsoft.com/en-us/windows/win32/api/winbase/ns-winbase-file_id_info) plus creation time help distinguish hard links and replacements.
- First launch uses the recipe readiness signal. No cold-cache claim is made.
- Private commit includes private virtual memory backed by the system. Private working set counts resident private pages. See [Windows memory counters](https://learn.microsoft.com/en-us/windows/win32/memory/memory-performance-information). Sum attributable processes per tick, then take the window median. Process I/O is logical and may include cached operations.
- CPU is measured in basis points. Divide user plus kernel CPU time by elapsed time and logical processor count, then multiply by 10,000. Display the difference primarily in percentage points.
- Distinguish S6 program residue, retained user projects and unclassified files. The first collector covers Cedar-owned locations. General services, all scheduled tasks, full-disk attribution, traffic, peak temporary usage and short-lived ETW activity remain outside the verified scope. Missing data stays null.

## Interpreting a result

Complete trials with a value and no quality flag contribute one observation each. They retain their full range. One or two values can be inspected but cannot produce a comparable delta. Three or more usable independent pairs and the same supported method allow a numerical comparison. This never grants a verified badge. For an even number of observations take the mean of the two middle values. Deltas use twice the median as an integer internally. Exports retain integer raw observations.

Relative change is 100 × (candidate − base) / base for positive bases. If the base is zero, show a new entry or no change. Budgets use strict greater-than limits. When both absolute and relative limits apply, both must be exceeded. The policy for a nonpositive base and for missing data is explicit per rule. Overlapping ranges suggest another trial. A budget violation makes no claim of statistical significance.

For the complete metric list generate the catalog and read `methods/lab-v1/index.html` or `v1/methods/lab-v1.json`. The synthetic fixture uses three values per metric. It has no underlying installer, measured date, process time series or after-close samples.
