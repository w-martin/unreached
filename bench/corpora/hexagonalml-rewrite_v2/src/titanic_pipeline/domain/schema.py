"""Column contracts for the raw inputs and the model features.

Only the columns the pipeline uses are declared; the notebook's other columns were dropped
before use, so they are not read. `type=` is set only where the notebook's own operations
show it (see plan.toml); other columns are left untyped rather than guessed.
"""

from typedframes import BaseSchema, Column

ID_COLUMN = "PassengerId"
TARGET_COLUMN = "Survived"
FEATURE_COLUMNS = ("Pclass", "Sex", "Age", "SibSp", "Parch", "Fare", "Embarked")
SUBMISSION_COLUMNS = ("PassengerId", "Survived")


class TrainRaw(BaseSchema):
    """The labelled training file, as read."""

    PassengerId = Column()
    Survived = Column()
    Pclass = Column(type=float)
    Sex = Column(type=str)
    Age = Column(type=float)
    SibSp = Column(type=float)
    Parch = Column(type=float)
    Fare = Column(type=float)
    Embarked = Column(type=str)


class TestRaw(BaseSchema):
    """The file to predict, as read."""

    PassengerId = Column()
    Pclass = Column(type=float)
    Sex = Column(type=str)
    Age = Column(type=float)
    SibSp = Column(type=float)
    Parch = Column(type=float)
    Fare = Column(type=float)
    Embarked = Column(type=str)


class FeatureRows(BaseSchema):
    """Records submitted to the API."""

    Pclass = Column(type=float)
    Sex = Column(type=str)
    Age = Column(type=float)
    SibSp = Column(type=float)
    Parch = Column(type=float)
    Fare = Column(type=float)
    Embarked = Column(type=str)
