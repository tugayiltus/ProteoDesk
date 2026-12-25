#!/usr/bin/env bash
# Mutation test: take six guards of the ID change and of the disconnect out of the client at once. Each belongs to one
# test, and exactly these six tests must fail.
# The source is put back at the end. Do not edit it while this runs.
# Needs the build prerequisites of .github/workflows/proteodesk-guards.yml. LOG_DIR names a folder that keeps the log.
set -euo pipefail
cd "$(dirname "$0")/../.."
sources=(src/hbbs_http/device_requests.rs src/server/connection.rs)
expected="a_connection_is_known_by_its_number_and_reference a_failed_report_keeps_the_old_id \
a_lost_registration_is_sent_again a_session_is_reported_only_after_it_has_ended \
a_session_that_does_not_end_is_an_error an_id_is_taken_only_when_hbbs_accepts_it"
originals="$(mktemp -d)"
log="${LOG_DIR:-$originals}/client-guards.log"
for source in "${sources[@]}"; do cp "$source" "$originals/$(basename "$source")"; done
restore() {
  for source in "${sources[@]}"; do cp "$originals/$(basename "$source")" "$source"; done
  rm -r "$originals"
}
trap restore EXIT
python3 - "${sources[@]}" <<'PY'
import sys
requests, connection = sys.argv[1:]
for path, guard, removed in (
    # an_id_is_taken_only_when_hbbs_accepts_it
    (requests, "Ok(UUID_MISMATCH | ID_EXISTS | INVALID_ID_FORMAT) => Ok(false)", "Ok(UUID_MISMATCH | ID_EXISTS | INVALID_ID_FORMAT) => Ok(true)"),
    # a_lost_registration_is_sent_again
    (requests, "            continue;\n        };\n        let answer = ", '            bail!("lost");\n        };\n        let answer = '),
    # a_failed_report_keeps_the_old_id
    (requests, '    send(address, "result", &report).await?;\n    if applied {', '    send(address, "result", &report).await.ok();\n    if applied {'),
    # a_session_is_reported_only_after_it_has_ended
    (requests, "    sync::close_connections(vec![id]);\n", ""),
    # a_session_that_does_not_end_is_an_error
    (requests, 'bail!("connection {id} is still open")', "Ok(())"),
    # a_connection_is_known_by_its_number_and_reference
    (connection, "*alive == id && reference == audit_ref", "*alive == id"),
):
    text = open(path, encoding="utf-8").read()
    if text.count(guard) != 1:
        sys.exit(f"stale: {guard}")
    open(path, "w", encoding="utf-8").write(text.replace(guard, removed))
PY
if cargo test --locked --lib -- device_requests sync a_connection_is_known 2>&1 | tee "$log"; then
  echo "SURVIVED: every test passed" >&2
  exit 1
fi
if ! grep -q '^test result: FAILED' "$log"; then
  echo "The tests did not run to the end: the code does not compile or the test program stopped" >&2
  exit 1
fi
failed="$(sed -nE 's/^test .*::([a-z_]+) \.\.\. FAILED$/\1/p' "$log" | LC_ALL=C sort | xargs)"
echo "failed:   $failed"
echo "expected: $expected"
if [ "$failed" != "$expected" ]; then
  echo "The failed tests are not exactly the expected ones" >&2
  exit 1
fi
echo "All six guards were caught"
