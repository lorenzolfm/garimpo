import concurrent.futures
import json
import pathlib
import threading
import time

import grpc
from garimpo.v1 import types_pb2, worker_pb2

QUEUE = pathlib.Path("/srv/queue")
EVENTS = pathlib.Path("/srv/events.jsonl")
LOGS = pathlib.Path("/srv/logs")
LEASE_SECS = 60
JOB_CORES = 1
JOB_MEMORY_MIB = 256


class ControlPlane:
    def __init__(self):
        self.lock = threading.Lock()
        self.applies = None
        self.budget = None
        self.accepting = False
        self.reason = None
        self.running = {}
        self.leased = set()

    def record(self, event, **fields):
        with EVENTS.open("a") as events:
            line = {"at": time.time(), "event": event, **fields}
            events.write(json.dumps(line) + "\n")

    def has_room(self):
        if not self.accepting or self.applies in (None, "suspended"):
            return False
        after = len(self.running) + 1
        return (
            after <= self.budget.max_jobs
            and after * JOB_CORES * 1000 <= self.budget.cores_millicores
            and after * JOB_MEMORY_MIB <= self.budget.memory_mib
        )

    def pair(self, request, _context):
        worker = types_pb2.Worker(id=1, name=request.name)
        return worker_pb2.PairResponse(worker=worker, bearer_token="a" * 64)

    def heartbeat(self, request, _context):
        with self.lock:
            applies = request.owner_budget.WhichOneof("applies")
            reason = request.gate.reason if request.HasField("gate") else None
            if (applies, reason) != (self.applies, self.reason):
                self.record("budget", applies=applies, reason=reason)
            self.applies = applies
            self.reason = reason
            self.budget = getattr(request.owner_budget, applies) if applies else None
            self.accepting = request.accepting_work
            limit = self.budget.max_jobs if self.budget else 1
        return worker_pb2.HeartbeatResponse(
            worker=types_pb2.Worker(id=1), build_concurrency_limit=limit
        )

    def lease(self, request, _context):
        lane = request.lane.WhichOneof("lane") if request.HasField("lane") else "build"
        with self.lock:
            waiting = sorted(
                (path for path in QUEUE.glob("*.json") if path.stem not in self.leased),
                key=lambda path: int(path.stem),
            )
            if lane != "build" or not waiting or not self.has_room():
                return worker_pb2.LeaseJobResponse()
            job_id = int(waiting[0].stem)
            spec = json.loads(waiting[0].read_text())
            self.leased.add(waiting[0].stem)
            self.running[job_id] = spec
            self.record("leased", job=job_id, applies=self.applies)
        return worker_pb2.LeaseJobResponse(assignment=assignment(job_id, spec))

    def renew(self, _request, _context):
        response = worker_pb2.RenewLeaseResponse()
        response.lease_expires_at.FromSeconds(int(time.time()) + LEASE_SECS)
        return response

    def release(self, request, _context):
        with self.lock:
            self.running.pop(request.job_id, None)
            self.record(
                "released",
                job=request.job_id,
                shed=request.shed,
                reason=request.gate_release.reason,
            )
        return worker_pb2.ReleaseLeaseResponse()

    def complete(self, request, _context):
        with self.lock:
            self.running.pop(request.job_id, None)
            outcome = request.WhichOneof("outcome")
            self.record(
                "completed",
                job=request.job_id,
                outcome=outcome,
                summary=getattr(request, outcome).summary_markdown,
            )
        return worker_pb2.CompleteJobResponse()

    def stream_logs(self, requests, _context):
        chunks = 0
        for request in requests:
            chunks += 1
            with (LOGS / str(request.job_id)).open("ab") as log:
                log.write(request.data)
        return worker_pb2.StreamLogsResponse(chunks_accepted=chunks)


    def upload_artifact(self, requests, _context):
        metadata = next(requests).metadata
        payload = b"".join(request.chunk for request in requests)
        self.record(
            "artifact",
            job=metadata.job_id,
            name=metadata.relative_path.rsplit("/", 1)[-1],
            metadata=json.loads(metadata.metadata_json),
            text=payload.decode(),
        )
        return worker_pb2.UploadJobArtifactResponse(artifact_public_id="a")


def nix_build(job_id, spec):
    limit = {"timeout_secs": spec["timeout_secs"]} if "timeout_secs" in spec else {}
    return limit | {
        "flake_ref": ".",
        "flake_attr": f"checks.{spec['system']}.job-{job_id}",
        "drv_path": spec["drv"],
        "derivation_name": f"job-{job_id}",
        "system": spec["system"],
        "outputs": {"out": spec["out"]},
        "cache_status": "not_built",
        "rebuild": False,
        "required_system_features": [],
    }


def assignment(job_id, spec):
    leased = worker_pb2.LeasedJobAssignment(lease_id=job_id)
    leased.lease_expires_at.FromSeconds(int(time.time()) + LEASE_SECS)
    leased.job.id = job_id
    leased.job.run_id = 1
    leased.job.lease_id = job_id
    leased.job.name = f"job-{job_id}"
    leased.job.state = types_pb2.JOB_STATE_LEASED
    leased.job.attempt = 1
    leased.job.max_attempts = 1
    if "mutation" in spec:
        leased.job.kind = types_pb2.JOB_KIND_MUTATION
        leased.job.spec_json = json.dumps(spec["mutation"])
    else:
        leased.job.kind = types_pb2.JOB_KIND_NIX_BUILD
        leased.job.spec_json = json.dumps(nix_build(job_id, spec))
    leased.run.id = 1
    leased.run.project_id = 1
    leased.run.ref_name = "refs/heads/main"
    leased.run.head_sha = "a" * 40
    leased.project.id = 1
    leased.project.slug = "demo"
    leased.project.github_owner = "demo"
    leased.project.github_repo = "demo"
    leased.project.default_branch = "main"
    leased.expected_size.cores_millicores = JOB_CORES * 1000
    leased.expected_size.memory_mib = JOB_MEMORY_MIB
    leased.assigned_cores = JOB_CORES
    return leased


def unary(handler, request):
    return grpc.unary_unary_rpc_method_handler(
        handler,
        request_deserializer=request.FromString,
        response_serializer=lambda response: response.SerializeToString(),
    )


def main():
    QUEUE.mkdir(parents=True, exist_ok=True)
    LOGS.mkdir(exist_ok=True)
    EVENTS.touch()
    control = ControlPlane()
    methods = {
        "Pair": unary(control.pair, worker_pb2.PairRequest),
        "Heartbeat": unary(control.heartbeat, worker_pb2.HeartbeatRequest),
        "LeaseJob": unary(control.lease, worker_pb2.LeaseJobRequest),
        "RenewLease": unary(control.renew, worker_pb2.RenewLeaseRequest),
        "ReleaseLease": unary(control.release, worker_pb2.ReleaseLeaseRequest),
        "CompleteJob": unary(control.complete, worker_pb2.CompleteJobRequest),
        "StreamLogs": grpc.stream_unary_rpc_method_handler(
            control.stream_logs,
            request_deserializer=worker_pb2.StreamLogsRequest.FromString,
            response_serializer=lambda response: response.SerializeToString(),
        ),
        "UploadJobArtifact": grpc.stream_unary_rpc_method_handler(
            control.upload_artifact,
            request_deserializer=worker_pb2.UploadJobArtifactRequest.FromString,
            response_serializer=lambda response: response.SerializeToString(),
        ),
    }
    server = grpc.server(concurrent.futures.ThreadPoolExecutor(max_workers=32))
    service = grpc.method_handlers_generic_handler("garimpo.v1.WorkerService", methods)
    server.add_generic_rpc_handlers((service,))
    server.add_insecure_port("127.0.0.1:50051")
    server.start()
    server.wait_for_termination()


main()
