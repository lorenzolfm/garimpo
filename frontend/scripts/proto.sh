set -eu

mkdir -p src/lib/proto
exec protoc \
  --plugin=protoc-gen-ts=./node_modules/.bin/protoc-gen-ts \
  --ts_out src/lib/proto \
  --ts_opt client_grpc1,long_type_number \
  --proto_path ../proto \
  ../proto/ci/v1/ci.proto \
  ../proto/ci/admin/v1/admin.proto
