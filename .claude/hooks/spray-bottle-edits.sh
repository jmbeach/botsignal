#\!/bin/bash

# Read JSON input from stdin
input=$(cat)

# Extract fields
new_string=$(echo "$input" | jq -r '.tool_input.new_string // .tool_input.content // ""')
old_string=$(echo "$input" | jq -r '.tool_input.old_string // ""')

BLOCKED_WORD="osascript"

deny() {
  jq -n --arg reason "$1" '{
    hookSpecificOutput: {
      hookEventName: "PreToolUse",
      permissionDecision: "deny",
      permissionDecisionReason: $reason
    }
  }'
}

# Only block if the blocked word is being added, not removed
if echo "$new_string" | grep -qi "$BLOCKED_WORD"; then
  # Allow if old_string also contains it (replacing/removing existing usage)
  if \! echo "$old_string" | grep -qi "$BLOCKED_WORD"; then
    deny "Do not use $BLOCKED_WORD. AppleScript/$BLOCKED_WORD is not performant. This application prefers native macos library solutions"
    exit 0
  fi
fi
