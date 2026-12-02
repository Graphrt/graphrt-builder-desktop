#!/usr/bin/env bash
# One-time bootstrap of Graphrt Studio on an AWS account, run by an admin from a laptop
# (everything after this is deployed by .github/workflows/studio.yml through the role made
# here). Idempotent: running it again updates the stack.
#
# Usage: deploy/studio/aws/bootstrap.sh
# Environment: AWS_PROFILE (default graphrt), AWS_REGION (default ap-southeast-1).
#
# The account must already have the GitHub OIDC provider token.actions.githubusercontent.com
# (stack github-deploy-roles makes it on the graphrt account), and the repository must use
# GitHub's immutable OIDC subject (repos/<repo>/actions/oidc/customization/sub).
set -euo pipefail

export AWS_PROFILE="${AWS_PROFILE:-graphrt}" AWS_REGION="${AWS_REGION:-ap-southeast-1}"
here="$(cd "$(dirname "$0")" && pwd)"

aws cloudformation deploy --stack-name graphrt-studio-bootstrap \
  --template-file "$here/bootstrap.yaml" --capabilities CAPABILITY_NAMED_IAM \
  --no-fail-on-empty-changeset --tags graphrt:studio=true

aws cloudformation describe-stacks --stack-name graphrt-studio-bootstrap \
  --query 'Stacks[0].Outputs[].[OutputKey,OutputValue]' --output text
