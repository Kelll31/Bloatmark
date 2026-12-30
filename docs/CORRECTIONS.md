# Correcting a result

1. Record the affected public series ID, method, profile fingerprint and artifact SHA-256. Describe the affected metric and expected behavior. Keep the report public-safe.
2. Preserve the old projection and the exact code revision in a restricted audit folder. Remove misleading links and badges from any active index pending review. If there is a privacy issue, remove the exposed file promptly and follow [security guidance](../SECURITY.md).
3. Reproduce in a separate guest or rerun the corrected aggregator against immutable evidence when the observations are adequate. A methodology change receives its own version. Add a regression test.
4. Regenerate a new projection and compute its ID. Never reuse the old public ID for different content. Record the old and replacement IDs, UTC review date, affected metrics and reason in the release log. Clearly mark the earlier entry as superseded in the maintained catalog or return a removal notice.
5. Have a second reviewer verify the correction, both links and the absence of private data. Reissue downstream integrations only with the owner's explicit approval.

The prototype exports local results only. Supersession notices and release logs remain an editorial responsibility. The exporter cannot publish, delete a remote result or assign verified status.
