# demo-pipeline

Generated from `main.py` by bettermlops.

## Where things are

```
src/demo_pipeline/
  entrypoints/      start here: train.py, evaluate.py, predict.py, serve.py
  domain/           the data-science logic: features, preprocessing, model spec
  application/      use cases (Train, Predict, Evaluate) and the ports they need
  container.py      wires adapters to use cases, lazily
  infrastructure/   generated plumbing (I/O, Keras, logging, tracing, manifest); no need to edit
schemas/features.schema.json   the API's request contract
config/pipeline.toml          every former magic value
```

Dependencies point inward: `entrypoints -> container -> infrastructure -> application -> domain`.

## Run

```
uv sync --group dev --extra keras --extra serve
uv run inv all
uv run demo-pipeline-train
uv run demo-pipeline-evaluate
uv run demo-pipeline-predict
uv run demo-pipeline-serve   # POST /predict, GET /schema, GET /health
```

`plan.toml` records what was recognised, what was corrected and the 4 choices made for you.
`runs/<timestamp>/manifest.json` records config and data hashes, seed, library versions, timings and metrics.
