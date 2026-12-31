set -eu

mkdir -p src/lib/proto
rm -f src/lib/proto/garimpo/v1/loops.ts src/lib/proto/garimpo/v1/loops.grpc-client.ts
rm -f src/lib/proto/garimpo/v1/analyses.ts src/lib/proto/garimpo/v1/analyses.grpc-client.ts
exec protoc \
  --plugin=protoc-gen-ts=./node_modules/.bin/protoc-gen-ts \
  --ts_out src/lib/proto \
  --ts_opt client_grpc1,long_type_bigint \
  --proto_path ../proto \
  ../proto/garimpo/v1/garimpo.proto \
  ../proto/garimpo/v1/types.proto \
  ../proto/garimpo/v1/worker.proto \
  ../proto/garimpo/v1/control.proto \
  ../proto/garimpo/v1/projects.proto \
  ../proto/garimpo/v1/runs.proto \
  ../proto/garimpo/v1/schedules.proto \
  ../proto/garimpo/v1/sentinel.proto \
  ../proto/garimpo/v1/data_sources.proto \
  ../proto/garimpo/v1/observability.proto \
  ../proto/garimpo/v1/inbox.proto \
  ../proto/garimpo/admin/v1/admin.proto
