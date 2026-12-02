"""Column contracts for the raw inputs and the model features.

Only the columns the pipeline uses are declared; the notebook's other columns were dropped
before use, so they are not read. `type=` is set only where the notebook's own operations
show it (see plan.toml); other columns are left untyped rather than guessed.
"""

from typedframes import BaseSchema, Column

ID_COLUMN = "uid"
TARGET_COLUMN = "label"
FEATURE_COLUMNS = ("kind", "x1", "x2")
SUBMISSION_COLUMNS = ("uid", "label")


class TrainRaw(BaseSchema):
    """The labelled training file, as read."""

    uid = Column()
    label = Column()
    kind = Column(type=str)
    x1 = Column(type=float)
    x2 = Column(type=float)


class TestRaw(BaseSchema):
    """The file to predict, as read."""

    uid = Column()
    kind = Column(type=str)
    x1 = Column(type=float)
    x2 = Column(type=float)


class FeatureRows(BaseSchema):
    """Records submitted to the API."""

    kind = Column(type=str)
    x1 = Column(type=float)
    x2 = Column(type=float)
