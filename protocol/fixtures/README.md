# Golden API responses

Real responses of the QuickShow API, produced by the `golden_fixtures` test in
`server/crates/quickshow-api/tests/api.rs` against the committed media fixtures. Client test
suites (Swift now, others later) decode these files, so a change to the JSON shape breaks
both the server test and the client tests until both sides agree.

Volatile values are normalised: tokens become `"token"`, the server ID `"server-id"`,
timestamps `1700000000`.

Regenerate after an intended API change:

```sh
cd server && QUICKSHOW_UPDATE_GOLDEN=1 cargo test -p quickshow-api --test api golden
```
