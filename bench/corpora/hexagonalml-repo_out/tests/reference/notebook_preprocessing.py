"""The preprocessing of `main.py`, verbatim, as the golden-master oracle.

Only the chained `inplace=True` calls were rewritten to assignments, because they do
nothing under pandas 3. Excluded from lint on purpose: it is the notebook's own code.
"""

import pandas as pd
import numpy as np
from sklearn import preprocessing


def run(train, test):
    def drop(frame, *columns):
        return frame.drop(list(columns), axis=1)
    train = drop(train, "label", "uid", "junk")
    test = drop(test, "uid", "junk")
    train["kind"] = train["kind"].replace({"a": 1, "b": 0})
    test["kind"] = test["kind"].replace({"a": 1, "b": 0})
    for c in ["x1", "x2"]:
        m = train[c].mean()
        train[c] = train[c].fillna(m)
        m = test[c].mean()
        test[c] = test[c].fillna(m)
    return train, test
