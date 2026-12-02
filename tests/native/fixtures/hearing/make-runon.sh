#!/usr/bin/env bash
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
engine=${1:?usage: make-runon.sh ENGINE_FOLDER WORK_FOLDER}
work=${2:?usage: make-runon.sh ENGINE_FOLDER WORK_FOLDER}
mkdir -p "$work"
port=
for _ in $(seq 50); do
  candidate=$((20000 + RANDOM % 40000))
  if ! (exec 3<>"/dev/tcp/127.0.0.1/$candidate") 2>/dev/null; then
    port=$candidate
    break
  fi
done
[ -n "$port" ] || { echo "no free local port" >&2; exit 1; }
(
  cd "$engine"
  LD_LIBRARY_PATH="$engine" exec "$engine/llama-server" \
    -m "$engine/LFM3-Omni-2B-Q4_K_M.gguf" -mm "$engine/mmproj-LFM3-Omni-2B-Q4_K_M.gguf" \
    --host 127.0.0.1 --port "$port" --jinja --reasoning off --temp 0 -c 8192 -ngl 0
) > "$work/engine.log" 2>&1 &
server=$!
trap 'kill "$server" 2>/dev/null; wait "$server" 2>/dev/null || true' EXIT
for _ in $(seq 600); do
  curl -sf "http://127.0.0.1:$port/health" > /dev/null && break
  kill -0 "$server" 2>/dev/null || { echo "the engine exited; see $work/engine.log" >&2; exit 1; }
  sleep 0.2
done
curl -sf "http://127.0.0.1:$port/health" > /dev/null || { echo "the engine did not become ready" >&2; exit 1; }
: > "$work/runon.s16"
: > "$work/runon.tsv"
index=0
while IFS=$'\t' read -r kind voice words; do
  index=$((index + 1))
  name=$(printf 'runon-%02d' "$index")
  jq -cn --arg input "$words" --arg voice "$voice" '{input: $input, voice: $voice, stream: true}' |
    curl -sf --max-time 120 -H 'Content-Type: application/json' --data-binary @- \
      -o "$work/$name.wav" "http://127.0.0.1:$port/v1/audio/speech"
  ffmpeg -loglevel error -y -i "$work/$name.wav" -af "silenceremove=start_periods=1:start_threshold=-45dB:start_silence=0.02,areverse,silenceremove=start_periods=1:start_threshold=-45dB:start_silence=0.02,areverse" -ar 16000 -ac 1 -f s16le "$work/$name.s16"
  samples=$(( $(stat -c %s "$work/$name.s16") / 2 ))
  cat "$work/$name.s16" >> "$work/runon.s16"
  printf '%s\t%s\t%s\t%s\n' "$name" "$kind" "$samples" "$words" >> "$work/runon.tsv"
done < "$here/runon-sentences.tsv"
kill "$server"
wait "$server" 2>/dev/null || true
trap - EXIT
cp "$work/runon.s16" "$work/runon.tsv" "$here/"
