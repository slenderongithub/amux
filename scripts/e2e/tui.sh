#!/bin/zsh
# Boot a core (fake model) in a temp project, and a second one whose team runs on two local models
# from the fake zoo that take turns in memory, and run the live TUI tests against them
# (TestLiveTUI, TestLiveTUILocalTeam).
NITI=${0:A:h:h:h}; SP=${0:A:h}
LLM=$((49100 + RANDOM % 300)); P=$(mktemp -d); P=${P:A}; S=$(mktemp -d)
export NITI_AUTH_FILE=$S/auth.json NITI_TRUST_FILE=$S/trust.json NITI_REMOTE_FILE=$S/remote.json NITI_TRUST=1 NITI_OFFLINE=1 NITI_MODELS_FILE=$S/models.json NITI_VERSION_FILE=$S/version.json NITI_LOCAL_MODELS_DIR=$S/local-models NITI_DISCOVER_DIRS=
bun $SP/fakellm.ts $LLM $S >/dev/null 2>&1 & LPID=$!
mkdir -p $P/.niti $P/src; echo 'export const a = 1;' > $P/src/a.ts
for id in backend frontend; do
  [[ $id == backend ]] && lead="    lead: true" || lead=""
  printf '  - id: %s\n    provider: custom\n    model: fake\n    role: %s\n    baseURL: http://127.0.0.1:%s/v1\n    systemPrompt: s\n%s\n    allowedTools: [read_file, write_file, edit]\n' $id $id $LLM "$lead"
done | { echo "agents:"; cat; echo "verify: false"; } > $P/.niti/agents.yaml
# One local model installed, for /models list.
bun -e "import { installZoo } from '$SP/fakezoo.ts'; installZoo('$S/local-models', 'native', 'gguf')"
sleep 0.5
cd $P && { bun run $NITI/src/cli.ts serve > $S/hs.txt 2> $S/core.log & CPID=$!; }; cd - >/dev/null

# The local team's core: two 6 GB zoo models on a 10 GB Mac (as scripts/e2e/local-matrix.ts runs
# them), on the scripted llama-server.
P2=$(mktemp -d); P2=${P2:A}; S2=$(mktemp -d)
mkdir -p $P2/.niti
Z1=$(bun -e "import { installZoo } from '$SP/fakezoo.ts'; console.log(installZoo('$S2/local-models', 'native', 'gguf'))")
Z2=$(bun -e "import { installZoo } from '$SP/fakezoo.ts'; console.log(installZoo('$S2/local-models', 'jsonline', 'gguf'))")
printf 'agents:\n  - id: backend\n    provider: local\n    model: %s\n    role: Backend\n    systemPrompt: Owns the server, APIs and data layer.\n    lead: true\n    allowedTools: [read_file, write_file, edit, shell, grep, glob]\n  - id: frontend\n    provider: local\n    model: %s\n    role: Frontend\n    systemPrompt: Owns the UI.\n    allowedTools: [read_file, write_file, edit, shell, grep, glob]\nverify: false\n' $Z1 $Z2 > $P2/.niti/agents.yaml
cd $P2 && {
  NITI_AUTH_FILE=$S2/auth.json NITI_TRUST_FILE=$S2/trust.json NITI_REMOTE_FILE=$S2/remote.json NITI_MODELS_FILE=$S2/models.json \
  NITI_VERSION_FILE=$S2/version.json NITI_LOCAL_MODELS_DIR=$S2/local-models NITI_MLX_ENGINE_DIR=$S2/mlx-engine \
  NITI_LLAMA_SERVER=$SP/fakellama.ts NITI_MLX_SERVER=$SP/fakemlx.ts NITI_HF_URL=http://127.0.0.1:9 \
  NITI_GPU_BUDGET=$((10 * 1024 ** 3)) NITI_LOCAL_SWAP_GRACE_MS=300 \
  bun run $NITI/src/cli.ts serve > $S2/hs.txt 2> $S2/core.log & C2PID=$!; }; cd - >/dev/null

trap "kill $CPID $C2PID $LPID 2>/dev/null" EXIT
for i in {1..50}; do [[ -s $S/hs.txt && -s $S2/hs.txt ]] && break; sleep 0.1; done
export NITI_E2E_URL=$(sed -E 's/.*"url":"([^"]+)".*/\1/' $S/hs.txt) NITI_E2E_TOKEN=$(sed -E 's/.*"token":"([^"]+)".*/\1/' $S/hs.txt)
export NITI_E2E_LOCAL_URL=$(sed -E 's/.*"url":"([^"]+)".*/\1/' $S2/hs.txt) NITI_E2E_LOCAL_TOKEN=$(sed -E 's/.*"token":"([^"]+)".*/\1/' $S2/hs.txt)
(cd $NITI/tui && go test -count=1 -run TestLiveTUI ./internal/session/ -v 2>&1 | tail -40; exit ${pipestatus[1]})
code=$?
echo "project $P  logs $S  (local team: project $P2  logs $S2)"
exit $code
