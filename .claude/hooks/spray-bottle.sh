#!/bin/bash

# Read JSON input from stdin
input=$(cat)

# Extract the command field
command=$(echo "$input" | jq -r '.command // ""')

# Block cargo commands
if echo "$command" | grep -qE '^\s*cargo\s+'; then
  cat <<'EOF'
Never run cargo commands yourself.
The user runs 'cargo make watch' and 'cargo make watch-tests' which output to watch.log and watch-tests.log respectively. You should simply read from those files instead of trying to build/test yourself.
If you need a package installed, just ask the user to install it.
EOF
  exit 2
fi
