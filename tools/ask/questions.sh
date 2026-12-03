#!/usr/bin/env bash
# Asks a real AI model the questions Ask AI is judged by, about a made-up home, and prints how
# each was answered. Use it after changing what the model is told, or to see how a model copes.
# It needs a server that speaks the OpenAI chat API:
#
#   LOUNGE_ASK_SERVER=http://192.168.0.20:11434 tools/ask/questions.sh
#   LOUNGE_ASK_SERVER=https://api.example.com LOUNGE_ASK_KEY=... LOUNGE_ASK_MODEL=small tools/ask/questions.sh
#
# With no model named it asks the first the server lists. LOUNGE_ASK_PASS is the share of
# questions, in percent, that must be met for it to pass, 80 unless said.
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd); ROOT=$(dirname "$(dirname "$HERE")")
: "${LOUNGE_ASK_SERVER:?name the server in LOUNGE_ASK_SERVER}"
export LOUNGE_ASK_REPORT=$(mktemp)
cd "$ROOT/android" && ./gradlew :feature:home:testDebugUnitTest --tests '*AskQuestionsTest*' --rerun --console=plain -q >/dev/null 2>&1
status=$?
if [ -s "$LOUNGE_ASK_REPORT" ]; then
  cat "$LOUNGE_ASK_REPORT"
else
  echo "The questions did not run. Run the test itself to see why: ./gradlew :feature:home:testDebugUnitTest --tests '*AskQuestionsTest*'" >&2
  [ $status -eq 0 ] && status=1
fi
rm -f "$LOUNGE_ASK_REPORT"
exit $status
