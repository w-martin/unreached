from pkg.api import Transformer


def test_model(model_fixture):
    assert model_fixture.live_method() == 8


def test_transformer():
    assert Transformer().fit([1]).transform([1]) == [1]
