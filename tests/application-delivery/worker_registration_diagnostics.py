"""Publish only the bounded observations from the installed worker controller."""
import json
from pathlib import Path
import sys

PHASES = {"baseline", "review", "enable", "enable_state", "task_definition", "start", "running", "stop",
          "drain", "limited_readback", "manual_console", "native_probe", "task_probe", "cleanup_status", "cleanup_definition", "disable", "cleanup_check"}
REASONS = {"subprocess_failed", "subprocess_timeout", "invalid_subprocess_json", "subprocess_unavailable",
           "missing_state", "missing_review", "launcher_protocol", "review_mismatch", "enable_not_observed",
           "scheduler_properties_mismatch", "registration_changed", "process_before_explicit_start",
           "cleanup_unconfirmed", "registration_replaced", "malformed_observation", "removal_not_attributed_to_disable",
           "normal_drain_not_observed", "stop_not_observed", "running_lease_or_process_missing", "running_process_mismatch",
           "expected_only_the_empty_first_run_goal", "unexpected_goals_campaigns_or_connections", "unexpected_campaign_execution",
           "worker_or_task_preexists", "two_normal_closes_required", "missing_ui_goal", "limited_readback_incomplete",
           "manual_console_incomplete", "manual_console_final_state_changed", "diagnostic_requires_setup_receipt"}
NATIVE_ERRORS = {"invalid_request", "installation_unavailable", "stale_review", "stale_revision",
                 "foreign_registration", "scheduler_unavailable", "store_unavailable", "busy", "platform_unsupported"}
TASK_FLAGS = {"markerMatches", "principalLiteral", "principalResolved", "triggerLiteral", "triggerResolved",
              "userPrincipal", "interactiveToken", "limited", "singleTrigger", "logonTrigger", "triggerEnabled", "triggerSchedule",
              "singleAction", "execAction", "actionPath", "argument", "workingDirectory",
              "enabled", "allowDemandStart", "singleInstance", "unlimitedDuration", "timeLimitIsZero",
              "delayAccepted", "delayIsZero", "nativeActionPathExact", "nativeDirectoryExact",
              "allowBatteryStart", "keepRunningOnBattery", "xmlAvailable", "xmlBound",
              "principalXmlResolved", "principalVerified", "triggerXmlResolved", "triggerVerified"}


READ_ERRORS = {"access_denied", "missing", "service_unavailable", "failed"}


def choice(row, fields):
    return {key: row[key] for key, allowed in fields.items()
            if isinstance(row.get(key), str) and row[key] in allowed}


def limited_readback(row):
    result = choice(row, {"point":{"connect","register","start","reply"},
                          "outcome":READ_ERRORS | {"observed","timeout"},
                          "cleanup":{"PASS","INCOMPLETE","NOT_RUN"}})
    child = row.get("child")
    if not isinstance(child, dict):
        return result
    scope = {k: child[k] for k in ("sameUser","sameSession","elevated") if type(child.get(k)) is bool}
    if type(child.get("integrityRid")) is int and 0 <= child["integrityRid"] <= 0xFFFF:
        scope["integrityRid"] = child["integrityRid"]
    output = {"scope": scope}
    for action in ("review", "status"):
        reply = child.get(action)
        if not isinstance(reply, dict):
            continue
        read = choice(reply, {"outcome":{"read","failed","timeout"}, "nativeStatus":NATIVE_ERRORS,
                              "registration":{"owned","owned_disabled","foreign","missing","unavailable"}})
        if type(reply.get("exitCode")) is int and -(2**31) <= reply["exitCode"] <= 2**32-1:
            read["exitCode"] = reply["exitCode"]
        read.update({key:reply[key] for key in ("sameRevision","currentRelease","configured","running")
                     if type(reply.get(key)) is bool})
        output[action] = read
    task = child.get("task")
    if isinstance(task, dict):
        observed = choice(task, {"point":{"connect","folder","get_task","definition","xml"},
                                 "outcome":READ_ERRORS | {"read"}})
        properties = task.get("properties")
        if isinstance(properties, dict):
            observed["properties"] = {key: properties[key] for key in sorted(TASK_FLAGS)
                                      if key in properties and (properties[key] is None or type(properties[key]) is bool)}
        output["task"] = observed
    file_result = READ_ERRORS | {"identity_unverified","readable"}
    output.update(choice(child, {"stateRead":file_result, "controlRead":file_result}))
    result["child"] = output
    return result


def project(report):
    source = report.get("diagnostics", {})
    out = {}
    if isinstance(source.get("limitedReadback"), dict):
        out["limitedReadback"] = limited_readback(source["limitedReadback"])
    manual = source.get("manualConsole")
    if isinstance(manual, dict):
        view = {}
        values = {"point":{"console","run","bind_payload","observe","ctrl_c","wait_exit","complete"},
                  "outcome":{"PASS","INCOMPLETE"}, "cleanup":{"PASS","INCOMPLETE","NOT_RUN"}}
        for key, allowed in values.items():
            if isinstance(manual.get(key), str) and manual[key] in allowed:
                view[key] = manual[key]
        for key in ("payloadBound","desktopAndTaskAbsent","ctrlCReturned","nativeStopped"):
            if type(manual.get(key)) is bool:
                view[key] = manual[key]
        for key, minimum, maximum in (("elapsedMs",0,45_000), ("aliveIntervals",0,2),
                                      ("exitCode",-(2**31),2**32-1), ("launcherExitCode",-(2**31),2**32-1)):
            if type(manual.get(key)) is int and minimum <= manual[key] <= maximum:
                view[key] = manual[key]
        out["manualConsole"] = view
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
    startup = source.get("startupObservation")
    if isinstance(startup, dict):
        ranges = (("quietSeconds", 30, 30), ("observationLimitSeconds", 55, 55),
                  ("betweenSamplesSeconds", 4, 4), ("maxSamples", 3, 3))
        if all(type(startup.get(key)) is int and low <= startup[key] <= high for key, low, high in ranges):
            out["startupObservation"] = {key: startup[key] for key, _, _ in ranges}
    if isinstance(source.get("startSamples"), list):
        samples = []
        for row in source["startSamples"][:10]:
            if not isinstance(row, dict) or row.get("stage") not in ("before","acknowledged","poll"):
                continue
            sample = {"stage":row["stage"]}
            if row.get("taskState") in ("unknown","disabled","queued","ready","running"):
                sample["taskState"] = row["taskState"]
            limits = (("elapsedMs", 3_600_000), ("afterAcknowledgedMs", 60_000), ("lastResult", 2**32-1), ("canonicalPayloadCount", 1000),
                      ("unreadablePathCount", 1000), ("payloadCount", 1000))
            for key, limit in limits:
                if type(row.get(key)) is int and 0 <= row[key] <= limit:
                    sample[key] = row[key]
            for key in ("lease","lastStartObserved","lastStopObserved","lastRunChanged","lastRunInWindow","runnerSessionZero"):
                if type(row.get(key)) is bool:
                    sample[key] = row[key]
            samples.append(sample)
        out["startSamples"] = samples
    if isinstance(source.get("startEvents"), dict):
        row = source["startEvents"]
        log = {}
        if row.get("channel") in ("unknown","disabled","read"):
            log["channel"] = row["channel"]
        for key in ("consoleAccountObserved","consoleAccountMatches"):
            if type(row.get(key)) is bool:
                log[key] = row[key]
        if log.get("channel") == "read" and isinstance(row.get("events"), list):
            events = []
            for event in row["events"][:24]:
                if not isinstance(event, dict) or type(event.get("id")) is not int or not 0 <= event["id"] <= 65535:
                    continue
                item = {"id":event["id"]}
                if type(event.get("result")) is int and 0 <= event["result"] <= 2**32-1:
                    item["result"] = event["result"]
                events.append(item)
            log["events"] = events
        out["startEvents"] = log
    return out


if __name__ == "__main__":
    input_file = Path(sys.argv[1])
    if input_file.stat().st_size > 64 * 1024:
        raise SystemExit(2)
    print(json.dumps(project(json.loads(input_file.read_bytes())), separators=(",",":")))
