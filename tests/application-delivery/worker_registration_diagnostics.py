"""Publish only the bounded observations from the installed worker controller."""
import json
from pathlib import Path
import sys

PHASES = {"baseline", "review", "enable", "enable_state", "task_definition", "start", "running", "stop",
          "drain", "native_probe", "task_probe", "cleanup_status", "cleanup_definition", "disable", "cleanup_check"}
REASONS = {"subprocess_failed", "subprocess_timeout", "invalid_subprocess_json", "subprocess_unavailable",
           "missing_state", "missing_review", "launcher_protocol", "review_mismatch", "enable_not_observed",
           "scheduler_properties_mismatch", "registration_changed", "process_before_explicit_start",
           "cleanup_unconfirmed", "registration_replaced", "malformed_observation", "removal_not_attributed_to_disable",
           "normal_drain_not_observed", "stop_not_observed", "running_lease_or_process_missing", "running_process_mismatch",
           "expected_only_the_empty_first_run_goal", "unexpected_goals_campaigns_or_connections", "unexpected_campaign_execution",
           "worker_or_task_preexists", "two_normal_closes_required", "missing_ui_goal"}
NATIVE_ERRORS = {"invalid_request", "installation_unavailable", "stale_review", "stale_revision",
                 "foreign_registration", "scheduler_unavailable", "store_unavailable", "busy", "platform_unsupported"}
TASK_FLAGS = {"markerMatches", "principalLiteral", "principalResolved", "triggerLiteral", "triggerResolved",
              "userPrincipal", "interactiveToken", "limited", "singleTrigger", "logonTrigger", "triggerEnabled", "triggerSchedule",
              "singleAction", "execAction", "actionPath", "argument", "workingDirectory",
              "enabled", "allowDemandStart", "singleInstance", "unlimitedDuration", "timeLimitIsZero",
              "delayAccepted", "delayIsZero", "nativeActionPathExact", "nativeDirectoryExact",
              "allowBatteryStart", "keepRunningOnBattery", "xmlAvailable", "xmlBound",
              "principalXmlResolved", "principalVerified", "triggerXmlResolved", "triggerVerified"}


def project(report):
    source = report.get("diagnostics", {})
    out = {}
    for key in ("failure", "cleanupFailure", "nativeProbeFailure", "taskProbeFailure"):
        if key in source:
            row = source[key]
            detail = {k:row[k] for k, allowed in (("phase",PHASES), ("reason",REASONS), ("nativeStatus",NATIVE_ERRORS))
                      if isinstance(row.get(k), str) and row[k] in allowed}
            exit_code = row.get("exitCode")
            if type(exit_code) is int and -(2**31) <= exit_code <= 2**32-1:
                detail["exitCode"] = exit_code
            out[key] = detail
    if "nativeState" in source:
        row = source["nativeState"]
        native = {k:row[k] for k, allowed in (("intent",{"disabled","preparing","enabled","paused"}),
                                              ("registration",{"missing","owned","owned_disabled","foreign","unavailable"}))
                  if isinstance(row.get(k), str) and row[k] in allowed}
        if type(row.get("revision")) is int and 0 <= row["revision"] <= 2**63-1:
            native["revision"] = row["revision"]
        native.update({k:row[k] for k in ("running","configured","installedReleaseCurrent") if type(row.get(k)) is bool})
        out["nativeState"] = native
    for task_key in ("configuredTask", "task"):
        if task_key not in source:
            continue
        row = source[task_key]
        if row.get("presence") in ("missing","present","unknown"):
            task = {"presence":row["presence"]}
            if row.get("query") in ("access_denied","service_unavailable","failed"):
                task["query"] = row["query"]
            if row["presence"] == "present":
                task.update({k:row[k] for k in sorted(TASK_FLAGS) if k in row and (row[k] is None or type(row[k]) is bool)})
            out[task_key] = task
    return out


if __name__ == "__main__":
    input_file = Path(sys.argv[1])
    if input_file.stat().st_size > 64 * 1024:
        raise SystemExit(2)
    print(json.dumps(project(json.loads(input_file.read_bytes())), separators=(",",":")))
