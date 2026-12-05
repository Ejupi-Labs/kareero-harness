"""Use only the installed campaign CLI and retain the evidence for the UI Gmail journey."""
import argparse
import json
import pathlib
import sqlite3
import subprocess
from contextlib import closing

from installed_documents import exact_document, read_rows
from installed_mail_acceptance import digest, require, require_uuid


def campaign(cli, verb, input_data, include_version=True):
    process = subprocess.run([cli, "campaign", verb], input=json.dumps(({"version":1} if include_version else {}) | input_data),
                             capture_output=True, text=True, timeout=100)
    require(process.returncode == 0, "installed campaign " + verb + " failed")
    return json.loads(process.stdout)


def make_binding(cli, case):
    status = campaign(cli, "status", {"includeChoices":True})
    goals = status["choices"]["goals"]
    require(len(goals) == 1 and goals[0]["title"] == case["goalTitle"], "wrong synthetic goal")
    require(len(status["campaigns"]) == 1,"expected one reviewed campaign")
    saved = status["campaigns"][0]
    plan = saved["plan"]
    require(plan["goalId"] == goals[0]["id"] and plan["query"] == case["query"] and plan["matching"]
            and plan["sourcePolicy"] == "official_boards_v1" and plan["maxRuns"] == 1, "wrong campaign or mandate")
    [attempt] = saved["attempts"]
    require([i["sourceUrl"] for i in attempt["leads"]] == [case["sourceUrl"]],"wrong publication in search result")
    scope = {"version":1,"campaignId":saved["campaignId"],"expectedRevision":saved["revision"],"operationId":attempt["operationId"]}
    state = campaign(cli, "candidate-status", {"goalId":plan["goalId"],"request":scope}, include_version=False)
    require(state["status"] == "shortlisted" and len(state["shortlist"]) == 1, "missing shortlist")
    [item] = state["candidates"]
    require(item["sourceUrl"] == case["sourceUrl"] and item["assessmentId"] == state["shortlist"][0], "different shortlisted publication")
    title = item["title"]
    require(isinstance(title, str) and 0 < len(title.strip()) <= 2000, "missing shortlisted candidate title")
    posting = campaign(cli,"posting",{"campaignId":saved["campaignId"],"operationId":attempt["operationId"],"verificationId":item["verificationId"]})
    require(posting["applicationEmail"]["evidence"]["mailbox"] == case["recipient"] and posting["sourceUrl"] == case["sourceUrl"],"published recipient differs")
    return {"goalId":plan["goalId"],"campaignId":saved["campaignId"],"assessmentId":item["assessmentId"],"verificationId":item["verificationId"],
            "candidateTitle":title}


def packet_members(names, members, document_database, originals):
    roles = {".pdf": "cv", ".docx": "cover_letter"}
    require(len(names) == 2 and all(pathlib.Path(n).name == n for n in names)
            and {pathlib.Path(n).suffix.lower() for n in names} == set(roles), "wrong input originals")
    expected = {}
    for name in names:
        rows = read_rows(document_database, """SELECT version_id,filename,format,interpretation,byte_length,
            digest,bytes,parent_version_id,duplicate_of FROM document_versions WHERE filename=? LIMIT 2""", (name,))
        require(len(rows) == 1, "original version missing or ambiguous")
        item = exact_document(rows[0], originals)
        expected[name] = {"role": roles[pathlib.Path(name).suffix.lower()], "filename": name,
                          "fileVersionId": require_uuid(item["fileVersionId"]), "contentDigest": item["sha256"]}
    require(len(members) == len(expected) and {m["filename"] for m in members} == set(expected)
            and all(m == expected[m["filename"]] for m in members), "saved packet members differ from imported originals")
    return [m["filename"] for m in members]


def finish_case(case, binding, database, originals):
    with closing(sqlite3.connect(database.resolve().as_uri() + "?mode=ro", uri=True)) as db:
        db.execute("PRAGMA query_only=ON")
        rows = db.execute("""SELECT operation,review_digest,record FROM packet_selections WHERE state='saved' AND goal=?
                          AND json_extract(record,'$.campaignId')=? AND json_extract(record,'$.assessmentId')=?
                          LIMIT 2""", (binding["goalId"],binding["campaignId"],binding["assessmentId"])).fetchall()
    require(len(rows) == 1, "expected exactly one saved packet")
    operation, review_digest, record = rows[0]
    require(review_digest == digest(record.encode()), "saved packet binding digest differs")
    packet = json.loads(record)
    require(packet["eligibility"]["observationRevision"]["verificationId"] == binding["verificationId"],"packet binding changed")
    names = packet_members(case["documents"], packet["members"], database.parent / "career-documents.sqlite3", originals)
    return ({key:case[key] for key in ("sourceUrl","sender","recipient","subject","body")} |
            {key:binding[key] for key in ("goalId","campaignId","assessmentId","verificationId")} | {"packetVersionId":operation, "packetReviewDigest":review_digest, "documents":names})


if __name__ == "__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("stage",choices=("campaign","packet"))
    for flag in ("case","binding","cli","packet-database","resolved-case"):
        parser.add_argument("--"+flag,type=pathlib.Path)
    args=parser.parse_args()
    case=json.loads(args.case.read_bytes())
    if args.stage == "campaign":
        result, output=make_binding(args.cli,case),args.binding
    else:
        result, output=finish_case(case,json.loads(args.binding.read_bytes()),args.packet_database,args.case.parent),args.resolved_case
    with output.open("x",encoding="utf-8") as file:
        json.dump(result,file)
