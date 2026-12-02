import pytest


@pytest.fixture
def model_fixture():
    from pkg.core import Model

    return Model()
