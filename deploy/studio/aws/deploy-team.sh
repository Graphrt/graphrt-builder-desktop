#!/usr/bin/env bash
# Deploy the stacks of one team (graphrt-studio-<team>-secrets, graphrt-studio-<team>)
# with a Studio image, the way the studio-deploy CI job does.
#
# Usage: deploy/studio/aws/deploy-team.sh
# Environment:
#   TEAM       team id (default insignia)
#   TAG        image tag in ECR graphrt-studio; empty keeps the image the stack runs now
#   WAKE       "true" wakes a sleeping editor after the deploy and waits until it runs
#   CFN_ROLE   role CloudFormation runs as (default graphrt-studio-cfn of this account)
#   AWS_REGION default ap-southeast-1
#
# The service keeps its current state: a sleeping editor stays asleep (only the task
# definition changes) and a running one is replaced (old task stopped first, see
# team.yaml). An on-demand backup of the team file system is taken before a new image
# goes out to a running editor.
set -euo pipefail

team="${TEAM:-insignia}"
tag="${TAG:-}"
wake="${WAKE:-false}"
[[ "$team" =~ ^[a-z][a-z0-9-]{2,30}$ ]] || { echo "bad team name: $team" >&2; exit 2; }
export AWS_REGION="${AWS_REGION:-ap-southeast-1}"
account="$(aws sts get-caller-identity --query Account --output text)"
cfn_role="${CFN_ROLE:-arn:aws:iam::${account}:role/graphrt-studio-cfn}"
registry="${account}.dkr.ecr.${AWS_REGION}.amazonaws.com"
cluster=graphrt-studio
service="graphrt-studio-${team}"
stack="graphrt-studio-${team}"
here="$(cd "$(dirname "$0")" && pwd)"

log() { printf '%s %s\n' "$(date -u +%H:%M:%S)" "$*"; }

aws cloudformation deploy --stack-name "${stack}-secrets" --template-file "$here/team-secrets.yaml" \
  --role-arn "$cfn_role" --no-fail-on-empty-changeset \
  --parameter-overrides "Team=${team}" --tags graphrt:studio=true "graphrt:team=${team}"

current_image="$(aws cloudformation describe-stacks --stack-name "$stack" \
  --query "Stacks[0].Parameters[?ParameterKey=='ImageUri'].ParameterValue" --output text 2>/dev/null || true)"
if [[ -n "$tag" ]]; then
  image="${registry}/graphrt-studio:${tag}"
  aws ecr describe-images --repository-name graphrt-studio --image-ids "imageTag=${tag}" >/dev/null
elif [[ -n "$current_image" && "$current_image" != "None" ]]; then
  image="$current_image"
else
  image="${registry}/graphrt-studio:bootstrap"
fi

# The placeholder tag `bootstrap` has no image behind it: keep the editor asleep and the
# office-hours wake off until a real image is deployed.
if [[ "$image" == *":bootstrap" ]]; then
  schedule=""
  desired="0"
  log "no Studio image yet: the $team editor stays asleep, office-hours wake off"
else
  schedule="cron(50 7 ? * MON-FRI *)"
  desired=""
fi

running="$(aws ecs describe-services --cluster "$cluster" --services "$service" \
  --query "services[?status=='ACTIVE'] | [0].desiredCount" --output text 2>/dev/null || echo None)"
if [[ "$running" == "1" && "$image" != "$current_image" ]]; then
  fs="$(aws cloudformation describe-stacks --stack-name "$stack" \
    --query "Stacks[0].Outputs[?OutputKey=='FileSystemArn'].OutputValue" --output text)"
  job="$(aws backup start-backup-job --backup-vault-name graphrt-studio --resource-arn "$fs" \
    --iam-role-arn "arn:aws:iam::${account}:role/graphrt-studio-backup" \
    --lifecycle DeleteAfterDays=14 --query BackupJobId --output text)"
  log "backup job $job of $fs started before the deploy"
fi

log "deploying $stack with $image"
aws cloudformation deploy --stack-name "$stack" --template-file "$here/team.yaml" \
  --role-arn "$cfn_role" --capabilities CAPABILITY_NAMED_IAM --no-fail-on-empty-changeset \
  --tags graphrt:studio=true "graphrt:team=${team}" \
  --parameter-overrides "Team=${team}" "ImageUri=${image}" "DesiredCount=${desired}" \
  "WakeSchedule=${schedule}"

if [[ "$wake" == "true" && "$desired" == "" ]]; then
  now="$(aws ecs describe-services --cluster "$cluster" --services "$service" \
    --query 'services[0].desiredCount' --output text)"
  if [[ "$now" == "0" ]]; then
    log "waking the $team editor"
    aws ecs update-service --cluster "$cluster" --service "$service" --desired-count 1 \
      --query 'service.desiredCount' --output text >/dev/null
  fi
fi

now="$(aws ecs describe-services --cluster "$cluster" --services "$service" \
  --query 'services[0].desiredCount' --output text)"
if [[ "$now" == "1" ]]; then
  log "waiting for the $team editor to be stable"
  aws ecs wait services-stable --cluster "$cluster" --services "$service"
  log "the $team editor runs $(aws ecs describe-services --cluster "$cluster" --services "$service" \
    --query 'services[0].taskDefinition' --output text)"
else
  log "the $team editor sleeps; it starts with the new task definition on the next wake"
fi
