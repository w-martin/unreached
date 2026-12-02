"""The preprocessing of `7vansh7_titanic.ipynb`, verbatim, as the golden-master oracle.

Only the chained `inplace=True` calls were rewritten to assignments, because they do
nothing under pandas 3. Excluded from lint on purpose: it is the notebook's own code.
"""

import numpy as np
import pandas as pd
from sklearn import preprocessing


def run(data, test_data):
    def clean_data(data,*drop_columns):
        print(drop_columns,"are dropped")
        column_array = []
        for x in drop_columns:
            column_array.append(x)
        drop = data.drop(column_array,axis=1)
        return drop
    cleaned_data = clean_data(data,"Survived","PassengerId","Name","Cabin","Ticket")
    test_data = clean_data(test_data,"PassengerId","Name","Cabin","Ticket")
    cleaned_data['Sex'] = cleaned_data['Sex'].replace({'male':1,'female':0})
    test_data['Sex'] = test_data['Sex'].replace({'male':1,'female':0})
    cleaned_data["Embarked"] = cleaned_data["Embarked"].fillna("E")
    columns = ["Age","SibSp","Parch","Fare"]
    for col in columns:
        mean_value = cleaned_data[f'{col}'].mean()
        cleaned_data[f'{col}'] = cleaned_data[f'{col}'].fillna(mean_value)
    test_data["Embarked"] = test_data["Embarked"].fillna("E")
    columns = ["Age","SibSp","Parch","Fare"]
    for col in columns:
        mean_value = test_data[f'{col}'].mean()
        test_data[f'{col}'] = test_data[f'{col}'].fillna(mean_value)
    le = preprocessing.LabelEncoder()
    cleaned_data['Embarked'] = le.fit_transform(cleaned_data['Embarked'])
    test_data['Embarked'] = le.fit_transform(test_data['Embarked'])
    def normalization(cleaned_data,feature):
        mean = cleaned_data[feature].mean()
        cleaned_data[feature] -= mean
        std = cleaned_data[feature].std()
        cleaned_data[feature] /= std
    features = ['Pclass','Sex',"Age","SibSp","Parch","Fare","Embarked"]
    for x in features:
        normalization(cleaned_data,x)
        normalization(test_data,x)
    return cleaned_data, test_data
