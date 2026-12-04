/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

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

            if (await hasArtifact("nightly-summary") && await hasArtifact("nightly-runtime"))
                return run;
        }
    }
}

module.exports = { findBaselineRun };
