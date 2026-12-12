#!/usr/bin/env bash
# CI-only image verification, not a deployment helper. Never run on Love.
set -euo pipefail
image=${1:?usage: relay-smoke.sh image}
test "$(docker image inspect --format '{{index .Config.Labels "service"}}' "$image")" = phemeral_relay
name="relay-ci-${GITHUB_RUN_ID:-manual}-${GITHUB_RUN_ATTEMPT:-1}"
network="$name-net"
marker="${RUNNER_TEMP:-/tmp}/$name-ready"
shutdown_test=
load_test=
cleanup() {
  rc=$?
  trap - EXIT
  for pid in "$shutdown_test" "$load_test"; do
    if [[ -n "$pid" ]] && kill -0 "$pid" 2>/dev/null; then
      kill "$pid" 2>/dev/null || true
      wait "$pid" || true # Original failure is preserved in rc.
    fi
  done
  if docker container inspect "$name" >/dev/null 2>&1; then
    docker logs "$name" > relay-container.log 2>&1 || { [[ "$rc" != 0 ]] || rc=1; }
    if grep -Eq 'PHR0|PHR1|PHM0|synthetic hello|02020202020202020202020202020202' relay-container.log; then
      echo 'Unexpected fixture data in application logs' >&2
      [[ "$rc" != 0 ]] || rc=1
    fi
    docker rm -f "$name" >/dev/null || { [[ "$rc" != 0 ]] || rc=1; }
  fi
  docker network rm "$network" >/dev/null || { [[ "$rc" != 0 ]] || rc=1; }
  rm -f "$marker" || { [[ "$rc" != 0 ]] || rc=1; }
  exit "$rc"
}
# Dedicated bridge + loopback-only publication. Docker internal networks suppress
# published ports; this is test isolation, not a claim of network-denial sandboxing.
docker network create "$network" >/dev/null
trap cleanup EXIT
[[ $(docker image inspect "$image" --format '{{.Os}}/{{.Architecture}}') == linux/amd64 ]]
[[ $(docker image inspect "$image" --format '{{.Config.User}}') == 65532:65532 ]]
docker run -d --name "$name" --network "$network" --read-only \
  --cap-drop ALL --security-opt no-new-privileges --memory 128m --memory-swap 128m \
  --cpus 1 --pids-limit 64 --ulimit nofile=256:256 \
  -e PHEMERAL_RELAY_ORIGIN=wss://relay-test.invalid \
  -p 127.0.0.1::8080 "$image" >/dev/null
port=$(docker port "$name" 8080/tcp | sed -n 's/^127\.0\.0\.1://p')
[[ "$port" =~ ^[0-9]+$ ]]
export RELAY_TEST_HTTP="http://127.0.0.1:$port"
ready=false
for _ in $(seq 1 60); do
  if curl -fsS --max-time 1 "$RELAY_TEST_HTTP/up" >/dev/null 2>&1; then ready=true; break; fi
  sleep 0.25
done
[[ "$ready" == true ]]
cargo test --locked -p phemeral-relay --test relay image_contract -- --exact
# Sample resources during a bounded, synthetic four-pair load. Not a capacity benchmark.
cargo test --locked -p phemeral-relay --test relay image_load -- --ignored --exact &
load_test=$!
for _ in $(seq 1 3); do
  docker stats --no-stream --format '{{.CPUPerc}} {{.MemUsage}} {{.PIDs}}' "$name" >> relay-resources.txt
  sleep 0.2
done
wait "$load_test"
load_test=
export RELAY_SHUTDOWN_MARKER="$marker"
rm -f "$marker"
cargo test --locked -p phemeral-relay --test relay image_sigterm -- --ignored --exact &
shutdown_test=$!
for _ in $(seq 1 100); do
  [[ ! -f "$marker" ]] || break
  kill -0 "$shutdown_test"
  sleep 0.05
done
[[ -f "$marker" ]]
start=$SECONDS
docker kill --signal TERM "$name" >/dev/null
# During its 250ms readiness withdrawal, /up must stop reporting 200.
status=$(curl -s --max-time 1 -o /dev/null -w '%{http_code}' "$RELAY_TEST_HTTP/up" || true)
[[ "$status" == 503 || "$status" == 000 ]] # Server may already have completed shutdown.
wait "$shutdown_test"
shutdown_test=
code=$(timeout 8 docker wait "$name")
[[ "$code" == 0 && $((SECONDS-start)) -le 8 ]]
printf 'SIGTERM exit=%s elapsed_seconds=%s\n' "$code" "$((SECONDS-start))" >> relay-resources.txt
# Restart the same bytes: no storage or credentials are supplied.
docker start "$name" >/dev/null
# Docker may reassign an ephemeral published port when a container restarts.
port=$(docker port "$name" 8080/tcp | sed -n 's/^127\.0\.0\.1://p')
[[ "$port" =~ ^[0-9]+$ ]]
export RELAY_TEST_HTTP="http://127.0.0.1:$port"
for _ in $(seq 1 60); do
  if curl -fsS --max-time 1 "$RELAY_TEST_HTTP/up" >/dev/null 2>&1; then break; fi
  sleep 0.25
done
curl -fsS --max-time 1 "$RELAY_TEST_HTTP/up" >/dev/null
cargo test --locked -p phemeral-relay --test relay image_contract -- --exact
