#!/usr/bin/env bash
# The fmt and clippy checks behind `cargo make lint`. Exits nonzero if either
# fails. See checks.py for the files it writes.
exec "$(dirname "$0")/checks.py" lint
