# Hosted Graphrt Studio

Graphrt Studio is the Desktop builder served to a browser by the `graphrt-studio` server.
This folder deploys the hosted Studio: one stack per team at `https://<team>.studio.graphrt.com`,
an editor that sleeps after 30 idle minutes and wakes on the next visit, and agents published
as APIs to AWS Lambda (`graphrt deploy --target lambda --direct`).

```text
Browser ─▶ Cloudflare Worker studio-<team>        (Custom Domain <team>.studio.graphrt.com)
             ├─ editor up    → fetch https://<team>-studio-origin.graphrt.com (HTTP, SSE, WebSocket)
             └─ editor down  → "Starting your Studio" page + signed call to the hub waker
           ─▶ origin record (proxied, the task writes its own IP on start, 192.0.2.1 on sleep)
             Full (strict) with a Cloudflare Origin CA certificate, Authenticated Origin Pulls
           ─▶ ECS Fargate service graphrt-studio-<team> (desiredCount 0 or 1, public IP, no ALB)
                one container: graphrt-studio on :8443, data on the team's EFS file system
Hub waker (Lambda graphrt-studio-waker) ─▶ ecs:UpdateService desiredCount=1 (never RunTask)
Sign-in, accounts, co-editing: the hosted collab https://collab.graphrt.com (Google)
```

## Layout

| Path | What |
|---|---|
| `Dockerfile` | The image: `graphrt-studio`, the web UI (`dist/`), the pinned graphrt CLI. ARM64 on Fargate. |
| `aws/bootstrap.yaml` + `bootstrap.sh` | Once per account, by an admin: GitHub deploy role `gha-studio-deploy`, CloudFormation role `graphrt-studio-cfn`, permissions boundary `graphrt-studio-boundary`, ECR `graphrt-studio`, AWS Backup role. |
| `aws/shared.yaml` | Public VPC in two zones without NAT, ECS cluster `graphrt-studio`, Cloudflare prefix list, Backup vault. |
| `aws/hub.yaml` | Central waker (Lambda + Function URL, HMAC), its scheduler role, AWS Budget alerts to hello@graphrt.com. |
| `aws/team-secrets.yaml` + `put-team-secrets.sh` | Per team: session key, secrets key, collab client secret (generated), Origin CA cert and DNS token (filled by the script). Retained on delete. |
| `aws/team.yaml` + `deploy-team.sh` | Per team: ECS service, EFS + access point + daily backup, task role, Lambda role `graphrt-<team>-lambda`, office-hours wake 07:50 WIB Mon-Fri. |
| `cloudflare/src/index.js` | The front Worker and the starting page. `teams/<team>.toml` is a team's Wrangler config. |
| `cloudflare/setup-zone.sh` | Once per zone: Authenticated Origin Pulls, Full (strict) for `*-studio-origin.graphrt.com`. |
| `smoke.sh` | Smoke test through Cloudflare. |

## Container contract

The task definition (`aws/team.yaml`) gives the server:

| Variable | Value |
|---|---|
| `STUDIO_TEAM` | team id, e.g. `insignia` |
| `STUDIO_PUBLIC_URL` | `https://<team>.studio.graphrt.com` |
| `STUDIO_COLLAB_URL` | `https://collab.graphrt.com` (external hub collab) |
| `STUDIO_COLLAB_CLIENT_ID` / `STUDIO_COLLAB_CLIENT_SECRET` | confidential web client `<team>-studio` at the hub |
| `STUDIO_COLLAB_WORKSPACE` | the team's workspace id at the hub (empty: the first owner picks) |
| `STUDIO_DATA_DIR` | `/data` (EFS); the exclusive lock is `/data/studio.lock` |
| `STUDIO_DIST_DIR` | `/app/dist` |
| `STUDIO_LISTEN` | `0.0.0.0:8443` (TLS) |
| `STUDIO_TLS_CERT_PEM`, `STUDIO_TLS_KEY_PEM` | Cloudflare Origin CA certificate and key |
| `STUDIO_TLS_CLIENT_CA_PEM` | Authenticated Origin Pulls CA (client certificates required when set) |
| `STUDIO_SESSION_KEY`, `STUDIO_SECRETS_KEY` | random, from Secrets Manager |
| `STUDIO_IDLE_MINUTES` | `30` (0 never sleeps) |
| `STUDIO_ORIGIN_HOSTNAME`, `STUDIO_CLOUDFLARE_ZONE_ID`, `STUDIO_CLOUDFLARE_DNS_TOKEN` | the origin record the task points at itself on start and parks on sleep |
| `STUDIO_ECS_CLUSTER`, `STUDIO_ECS_SERVICE` | for `UpdateService desiredCount=0` on sleep |
| `STUDIO_DEPLOY_PREFIX`, `STUDIO_LAMBDA_ROLE_ARN` | publish as `<team>-<name>` with `--set role_arn=<role>` |
| `STUDIO_GRAPHRT_CLI` | `/usr/local/bin/graphrt` |
| `AWS_REGION` | credentials come from the task role, no static keys |

The container runs as 65532 with a read-only root file system (writable: `/data`, `/tmp`),
answers `GET /readyz` with 200 when ready, and marks its own responses with an `x-studio`
header so the Worker can tell them from Cloudflare's error pages.

## First setup (done for the graphrt account, ap-southeast-1)

1. `deploy/studio/aws/bootstrap.sh` (admin profile).
2. GitHub environment `studio` (branches `feat/studio`, `main`) with secret
   `CLOUDFLARE_API_TOKEN` (Workers Scripts, Workers Routes, DNS on graphrt.com) and variable
   `CLOUDFLARE_ACCOUNT_ID`.
3. `deploy/studio/cloudflare/setup-zone.sh`.
4. Run the `Studio` workflow once (it makes the shared, hub and team stacks), then
   `deploy/studio/aws/put-team-secrets.sh <team>` for the Origin CA certificate and DNS token.
5. Activate the cost allocation tag `graphrt:studio` in Billing (it shows up a day after
   the first tagged usage); until then the `graphrt-studio` budget counts nothing.
6. Register the team's web client at the hub collab (redirect
   `https://<team>.studio.graphrt.com/auth/callback`, secret from
   `graphrt-studio/<team>/collab-client-secret`).

## Deploying

Every push to `feat/studio` runs `.github/workflows/studio.yml`: `studio-check` (cfn-lint,
shellcheck, Worker tests) → `studio-image` (ARM64 image to ECR, tag = commit) →
`studio-deploy` (stacks; a sleeping editor stays asleep and only gets the new task
definition, a running one is backed up and replaced, old task stopped first) →
`studio-worker` (Wrangler) + `smoke.sh`. Run it by hand to deploy another team, to wake
the editor after the deploy (`wake`), or to roll back to an older image (`image_tag`).

## Operating

```sh
export AWS_PROFILE=graphrt AWS_REGION=ap-southeast-1
# Wake or check the editor
aws ecs update-service --cluster graphrt-studio --service graphrt-studio-insignia --desired-count 1
aws ecs describe-services --cluster graphrt-studio --services graphrt-studio-insignia \
  --query 'services[0].[desiredCount,runningCount]'
# Logs
aws logs tail /graphrt-studio/insignia --follow
aws logs tail /aws/lambda/graphrt-studio-waker --since 1h
# Put it to sleep by hand
aws ecs update-service --cluster graphrt-studio --service graphrt-studio-insignia --desired-count 0
```

Restore: AWS Backup keeps 14 daily recovery points of each team file system in the vault
`graphrt-studio`; restore to a new file system and point the team stack at it.
