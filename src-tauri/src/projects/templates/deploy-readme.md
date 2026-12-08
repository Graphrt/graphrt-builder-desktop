# Running this agent without the app

This agent is the workflow `{main}` and the files next to it. These recipes are a starting point: **test each one in
your own environment before relying on it** (a plugin missing from the image, a folder the container cannot read, a
secret that is not set all show up on the first run).

## What it needs

- The `graphrt` CLI, or the image `ghcr.io/graphrt/graphrt` (version 0.12 or newer).
- The plugins the workflow uses (the `type:` of its steps before the dot, such as `duckdb`, `excel-csv`,
  `pptx-template`): `graphrt plugin install <name>`; in an image, install them in a derived image.
- The files it reads (the inputs of its `start` step) in a folder the run can read, and a folder for its results.
- The keys it needs, as environment variables (see `graphrt inspect {main}`, which lists the inputs and
  environment variables). Never write a key into a file of this folder.

## Once, from a terminal

```sh
graphrt validate {main}
graphrt run {main} --input month=2026-10
```

## In a container

```Dockerfile
FROM ghcr.io/graphrt/graphrt:latest
COPY . /project
WORKDIR /project
# plugins the workflow uses go here, for example:
# RUN graphrt plugin install duckdb excel-csv pptx-template
ENTRYPOINT ["graphrt", "run", "{main}"]
```

```sh
docker run --rm -v "$PWD/data:/project/uploads:ro" -v "$PWD/out:/project/reports" \
  -e OPENAI_API_KEY ghcr.io/your-org/this-agent --input month=2026-10
```

## Every month, on Kubernetes

```yaml
apiVersion: batch/v1
kind: CronJob
metadata: { name: this-agent }
spec:
  schedule: "0 8 2 * *"            # the 2nd of each month at 08:00
  jobTemplate:
    spec:
      template:
        spec:
          restartPolicy: Never
          containers:
            - name: run
              image: ghcr.io/your-org/this-agent:latest
              args: ["--input", "month=2026-10"]    # a job script sets the month of the run
              envFrom: [{ secretRef: { name: this-agent-keys } }]
              volumeMounts:
                - { name: data, mountPath: /project/uploads, readOnly: true }
                - { name: out, mountPath: /project/reports }
          volumes:
            - { name: data, persistentVolumeClaim: { claimName: this-agent-data } }
            - { name: out, persistentVolumeClaim: { claimName: this-agent-out } }
```

A cron expression cannot say "the 2nd working day". Run it on a fixed date, or have the job script check the date
and stop on a weekend.

This file is written once, when the agent is built. The app never changes it afterwards.
