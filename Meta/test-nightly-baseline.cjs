/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

const assert = require("node:assert/strict");
const { test } = require("node:test");
const { findBaselineRun } = require("./nightly_baseline.cjs");

const repo = { owner: "owner", repo: "ladybird" };
const requiredArtifacts = { "nightly-summary": false, "nightly-runtime": false };

function run(id, overrides = {}) {
    return {
        id,
        run_number: id,
        event: "schedule",
        head_repository: { full_name: "owner/ladybird" },
        status: "completed",
        conclusion: "success",
        ...overrides,
    };
}

function suiteJobs(overrides = {}) {
    return ["wpt (1)", "wpt (2)", "test262", "sites", "summary"].map(name => ({
        name,
        run_attempt: 1,
        conclusion: overrides[name] || "success",
    }));
}

function github(pages, artifacts, jobs = {}) {
    const listWorkflowRuns = () => {};
    const listJobsForWorkflowRun = ({ run_id }) => jobs[run_id] || suiteJobs();
    return {
        paginate: Object.assign(async (method, parameters) => {
            assert.equal(method, listJobsForWorkflowRun);
            assert.equal(parameters.filter, "all");
            return method(parameters);
        }, {
            async *iterator(method, parameters) {
                assert.equal(method, listWorkflowRuns);
                assert.equal(parameters.workflow_id, "fork-nightly.yml");
                assert.equal(parameters.branch, "master");
                assert.equal(parameters.status, "completed");
                for (const page of pages)
                    yield { data: page.filter(run => run.status === parameters.status) };
            },
        }),
        rest: {
            actions: {
                listWorkflowRuns,
                listJobsForWorkflowRun,
                async listWorkflowRunArtifacts({ run_id, name }) {
                    assert.ok(Object.hasOwn(artifacts, run_id), `Unexpected artifact lookup for run ${run_id}`);
                    const expired = artifacts[run_id][name];
                    return { data: { artifacts: expired === undefined ? [] : [{ name, expired }] } };
                },
            },
        },
    };
}

test("uses the newest eligible run even if the summary failed", async () => {
    const latest = run(4, { conclusion: "failure", event: "workflow_dispatch" });
    const client = github([[
        run(7),
        run(6),
        run(5, { status: "in_progress" }),
        latest,
        run(3),
    ]], { 4: requiredArtifacts, 3: requiredArtifacts });
    assert.equal(await findBaselineRun(client, repo, 6), latest);
});

test("skips ineligible runs and searches further pages for both artifacts on one run", async () => {
    const eligible = run(2);
    const client = github([
        [
            run(7, { event: "push" }),
            run(6, { head_repository: { full_name: "other/ladybird" } }),
            run(5),
            run(4),
        ],
        [run(3), eligible],
    ], {
        5: { "nightly-summary": false, "nightly-runtime": true },
        4: { "nightly-runtime": false },
        3: { "nightly-summary": false },
        2: requiredArtifacts,
    });
    assert.equal(await findBaselineRun(client, repo, 8), eligible);
});

test("does not use a run without a live summary and runtime", async () => {
    const client = github([[run(1)]], { 1: { "nightly-summary": true, "nightly-runtime": false } });
    assert.equal(await findBaselineRun(client, repo, 2), undefined);
});

test("skips a retained summary when a required suite did not finish", async () => {
    const eligible = run(1, { conclusion: "failure" });
    const client = github([[run(4), run(3), run(2), eligible]], {
        4: requiredArtifacts, 3: requiredArtifacts, 2: requiredArtifacts, 1: requiredArtifacts,
    }, {
        4: suiteJobs({ "wpt (2)": "failure" }),
        3: suiteJobs({ test262: "failure" }),
        2: suiteJobs({ sites: "failure" }),
        1: suiteJobs({ sites: "skipped", summary: "failure" }),
    });
    assert.equal(await findBaselineRun(client, repo, 5), eligible);
});

test("uses the latest attempt of each suite after partial reruns", async () => {
    const eligible = run(1, { conclusion: "failure" });
    const client = github([[run(2), eligible]], {
        2: requiredArtifacts, 1: requiredArtifacts,
    }, {
        2: [
            { name: "wpt (2)", run_attempt: 2, conclusion: "failure" },
            ...suiteJobs(),
        ],
        1: [
            ...suiteJobs({ "wpt (2)": "failure" }),
            { name: "wpt (2)", run_attempt: 2, conclusion: "success" },
            { name: "summary", run_attempt: 3, conclusion: "failure" },
        ],
    });
    assert.equal(await findBaselineRun(client, repo, 3), eligible);
});
