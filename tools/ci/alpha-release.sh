#!/usr/bin/env bash
# One protected prerelease only. The operator pins the reviewed source before tagging.
set -euo pipefail
[[ "$GITHUB_EVENT_NAME" == push && "$GITHUB_REF" == refs/tags/v0.3.0-alpha.1 &&
   "$GITHUB_REF_PROTECTED" == true && "$GITHUB_SHA" =~ ^[a-f0-9]{40}$ &&
   "$GITHUB_SHA" == "$ALPHA_RELEASE_SHA" ]] || {
    echo "::error::Expected the protected alpha.1 tag and an explicitly approved ALPHA_RELEASE_SHA."
    exit 1
}
for ref in HEAD "$GITHUB_REF" refs/remotes/origin/develop/0.3.0; do
    commit=$(git rev-parse --verify "$ref^{commit}")
    [[ "$commit" == "$GITHUB_SHA" ]] || {
        echo "::error::$ref does not match the approved development commit."
        exit 1
    }
done
# Successful PR Validation 51089684843. Only documentation and this release
# procedure may differ from the tested application. Never consume PR binaries.
tested=0837de7237b03263e55cf7524894ded6cb18a1a0
git merge-base --is-ancestor "$tested" HEAD
git diff --exit-code --no-renames --name-only "$tested" HEAD -- . \
    ':(exclude)docs/**' ':(exclude)CHANGELOG.md' ':(exclude).github/workflows/release.yml' \
    ':(exclude)tools/ci/release-candidate.py' ':(exclude)tools/ci/alpha-release.sh' ':(exclude)tools/ci/test-release-workflow.py'
echo "::notice::Approved alpha.1 packaging without repeating Validation at $GITHUB_SHA"
