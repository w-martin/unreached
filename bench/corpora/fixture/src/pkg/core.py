import os

DEAD_CONST = 42
LIVE_CONST = 7


def live_helper(x):
    return x + LIVE_CONST


def dead_public(x):
    return x * 2


def _dead_private():
    return 1


class DeadPublicClass:
    pass


class Model:
    def live_method(self):
        return live_helper(1)

    def unused_method(self):
        return 2

    def __repr__(self):
        return "Model()"


def has_unreachable():
    return 1
    print("never")


def dead_only_called_by_dead():
    return dead_chain_leaf()


def dead_chain_leaf():
    return 3
