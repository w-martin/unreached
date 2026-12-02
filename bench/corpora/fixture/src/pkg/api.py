from dataclasses import dataclass

import click
from fastapi import FastAPI
from pydantic import BaseModel

from pkg.core import Model

app = FastAPI()


class Item(BaseModel):
    name: str
    price_in_pence: int


@dataclass
class Settings:
    timeout_seconds: int = 30


@app.get("/items")
def list_items() -> list[Item]:
    return [Item(name="a", price_in_pence=1)]


@click.command()
def cli_command():
    click.echo(Model().live_method())


def exported_api():
    return Settings().timeout_seconds


def called_via_getattr():
    return "dyn"


def dispatch(name):
    return getattr(__import__("pkg.api", fromlist=["x"]), name)()


class Transformer:
    def fit(self, X, y=None):
        return self

    def transform(self, X):
        return X
