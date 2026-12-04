/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

async function hasCompletedSuites(github, repo, runId) {
    const attempts = await github.paginate(github.rest.actions.listJobsForWorkflowRun, {
        ...repo, run_id: runId, filter: "all", per_page: 100,
    });
    const latestByName = new Map();
    for (const job of attempts) {
        const latest = latestByName.get(job.name);
        if (!latest || job.run_attempt > latest.run_attempt)
            latestByName.set(job.name, job);
    }
    const jobs = [...latestByName.values()];
    const wpt = jobs.filter(job => /^wpt \(\d+\)$/.test(job.name));
    return wpt.length > 0 && wpt.every(job => job.conclusion === "success")
        && jobs.some(job => job.name === "test262" && job.conclusion === "success")
        && jobs.some(job => job.name === "sites" && ["success", "skipped"].includes(job.conclusion));
}

async function findBaselineRun(github, repo, runNumber) {
    const runs = github.paginate.iterator(github.rest.actions.listWorkflowRuns, {
        ...repo, workflow_id: "fork-nightly.yml", branch: "master", status: "completed", per_page: 30,
    });
    for await (const { data } of runs) {
        for (const run of data) {
            if (run.event !== "schedule" && run.event !== "workflow_dispatch")
                continue;
            if (run.head_repository?.full_name !== `${repo.owner}/${repo.repo}` || run.run_number >= runNumber)
                continue;

            async function hasArtifact(name) {
                const { data: { artifacts } } = await github.rest.actions.listWorkflowRunArtifacts({
                    ...repo, run_id: run.id, name,
                });
                return artifacts.some(artifact => !artifact.expired);
            }

            if (await hasArtifact("nightly-summary") && await hasArtifact("nightly-runtime")
                && await hasCompletedSuites(github, repo, run.id))
                return run;
        }
    }
}

module.exports = { findBaselineRun };
