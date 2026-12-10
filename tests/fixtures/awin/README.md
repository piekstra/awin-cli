# Fixtures

Every file here is invented. None is a capture of a real Awin answer: the
shapes follow Awin's own documentation (help.awin.com / developer.awin.com,
the success.awin.com articles, and the Publisher API wiki pages Awin
published until 2024), written 2026-12-10 before the publisher account had a
token. `docs/api.md` names the page each shape comes from.

Rules, enforced by `tests/no_personal_data.rs`:

- Publisher ids are `1000001` and `1000002`; advertiser ids `2000001` to
  `2000003`; transaction, payment and offer ids are mostly zeros.
- Names say `Example`; every web address is at `example.com`, Awin's own
  hosts (`awin1.com`, `ui.awin.com`) or `tidd.ly/synthetic…`.
- Amounts are round invented numbers.
- `error-unauthorized.json` is the body api.awin.com answered to an invalid
  token on 2026-12-10, which names no account.

The shapes were then checked against live answers from Awin's API
(`docs/api.md` marks them **live**) and the fixtures changed to match: a
capitalized programme `status`, a numeric quota `limit`, offer dates with an
offset, a pending programme with an empty `commissionRange`, and the error
codes `missing.relationship` and `input.validation`. The field names of
those error bodies were not captured; the fixtures assume
`{"error", "description"}`, the shape of Awin's 401 bodies.

When a real answer differs from a fixture, change the fixture to the real
shape with invented values, and note the difference in `docs/api.md`. Never
commit a real answer.
