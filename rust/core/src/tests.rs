//! End-to-end behaviour of `check` on small projects written to a temporary directory.

use crate::{check, Confidence};
use std::fs;
use std::path::Path;

/// Write `files` (path, text) under a fresh project root and check it.
fn findings(files: &[(&str, &str)]) -> Vec<(String, &'static str, String, Confidence)> {
    let dir = tempfile::tempdir().expect("temp dir");
    let root = fs::canonicalize(dir.path()).expect("canonical root");
    for (relative, text) in files {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().expect("has a parent")).expect("create directories");
        fs::write(path, text).expect("write file");
    }
    check(std::slice::from_ref(&root), &crate::Config::default())
        .expect("the check runs")
        .findings
        .into_iter()
        .map(|finding| {
            let path = finding.path.strip_prefix(&root).unwrap_or(Path::new("?"));
            (
                path.to_string_lossy().replace('\\', "/"),
                finding.rule.code(),
                finding.name.unwrap_or_default(),
                finding.confidence,
            )
        })
        .collect()
}

fn high(files: &[(&str, &str)]) -> Vec<(String, &'static str, String)> {
    findings(files)
        .into_iter()
        .filter(|finding| finding.3 == Confidence::High)
        .map(|(path, code, name, _)| (path, code, name))
        .collect()
}

fn names<'a>(found: &'a [(String, &'static str, String)]) -> Vec<&'a str> {
    found.iter().map(|(_, _, name)| name.as_str()).collect()
}

const SCRIPT: &str = "[project.scripts]\ncli = \"app.cli:main\"\n";

#[test]
fn an_uncalled_function_and_what_only_it_calls_are_unused() {
    let found = high(&[
        ("pyproject.toml", SCRIPT),
        ("app/__init__.py", ""),
        ("app/cli.py", "def main():\n    helper()\n\ndef helper():\n    pass\n\ndef dead():\n    leaf()\n\ndef leaf():\n    pass\n"),
    ]);

    assert_eq!(names(&found), ["dead", "leaf"]);
    assert!(found
        .iter()
        .all(|(path, code, _)| path == "app/cli.py" && *code == "UR001"));
}

#[test]
fn classes_and_module_variables_are_checked_too() {
    let found = high(&[
        ("pyproject.toml", SCRIPT),
        ("app/__init__.py", ""),
        (
            "app/cli.py",
            "LIMIT = 3\nUNUSED = 4\n_private = 5\n__version__ = '1'\n\nclass Used:\n    pass\n\nclass Unused:\n    pass\n\ndef main():\n    return Used(), LIMIT\n",
        ),
    ]);

    assert_eq!(
        found
            .iter()
            .map(|(_, code, name)| (*code, name.as_str()))
            .collect::<Vec<_>>(),
        [
            ("UR006", "UNUSED"),
            ("UR006", "_private"),
            ("UR002", "Unused")
        ]
    );
}

#[test]
fn references_resolve_through_imports_reexports_and_relative_imports() {
    let found = high(&[
        ("pyproject.toml", SCRIPT),
        ("app/__init__.py", "from .tools import exported\n"),
        ("app/tools.py", "def exported():\n    pass\n\ndef via_module():\n    pass\n\ndef unused():\n    pass\n"),
        ("app/cli.py", "from app import exported\nfrom . import tools\n\ndef main():\n    exported()\n    tools.via_module()\n"),
    ]);

    assert_eq!(names(&found), ["unused"]);
}

#[test]
fn tests_and_their_fixtures_are_roots() {
    let found = high(&[
        ("pkg/__init__.py", ""),
        ("pkg/lib.py", "def tested():\n    pass\n\ndef untested():\n    pass\n"),
        (
            "tests/conftest.py",
            "import pytest\n\n@pytest.fixture\ndef thing():\n    return 1\n\n@pytest.fixture(autouse=True)\ndef setup():\n    pass\n",
        ),
        ("tests/test_lib.py", "from pkg.lib import tested\n\ndef test_it(thing):\n    tested()\n\ndef helper_nobody_calls():\n    pass\n"),
    ]);

    assert_eq!(names(&found), ["untested", "helper_nobody_calls"]);
}

#[test]
fn a_registering_decorator_or_a_string_only_makes_it_a_review_finding() {
    let all = findings(&[
        ("pyproject.toml", SCRIPT),
        ("app/__init__.py", ""),
        (
            "app/cli.py",
            "from plugins import Registry\n\napp = Registry()\n\n@app.handler('/')\ndef route():\n    pass\n\ndef by_name():\n    pass\n\ndef main():\n    return getattr(app, 'by_name')\n",
        ),
    ]);

    let review: Vec<&str> = all
        .iter()
        .filter(|f| f.3 == Confidence::Review)
        .map(|f| f.2.as_str())
        .collect();
    assert!(all.iter().all(|f| f.3 == Confidence::Review), "{all:?}");
    assert!(
        review.contains(&"route") && review.contains(&"by_name"),
        "{review:?}"
    );
}

#[test]
fn transparent_decorators_do_not_keep_a_function_alive() {
    let found = high(&[
        ("pyproject.toml", SCRIPT),
        ("app/__init__.py", ""),
        ("app/cli.py", "import functools\n\n@functools.cache\ndef cached():\n    pass\n\ndef main():\n    pass\n"),
    ]);

    assert_eq!(names(&found), ["cached"]);
}

#[test]
fn an_unimported_module_is_reported_once_not_its_contents() {
    let found = high(&[
        ("pyproject.toml", SCRIPT),
        ("app/__init__.py", ""),
        ("app/cli.py", "def main():\n    pass\n"),
        (
            "app/orphan.py",
            "def a():\n    pass\n\ndef b():\n    pass\n",
        ),
        ("app/gone/__init__.py", "X = 1\n"),
        ("app/gone/inner.py", "def c():\n    pass\n"),
        ("app/marker/__init__.py", ""),
    ]);

    assert_eq!(
        found
            .iter()
            .map(|(path, code, _)| (path.as_str(), *code))
            .collect::<Vec<_>>(),
        [
            ("app/gone/__init__.py", "UR011"),
            ("app/orphan.py", "UR011")
        ]
    );
}

#[test]
fn a_dotted_path_in_a_config_file_is_a_root() {
    let found = high(&[
        ("pyproject.toml", SCRIPT),
        ("app/__init__.py", ""),
        ("app/cli.py", "def main():\n    pass\n"),
        (
            "app/models.py",
            "class Net:\n    pass\n\nclass Spare:\n    pass\n",
        ),
        ("configs/model.yaml", "_target_: app.models.Net\n"),
    ]);

    assert_eq!(names(&found), ["Spare"]);
}

#[test]
fn a_main_guard_makes_a_script_a_root() {
    let found = high(&[
        ("tool.py", "def run():\n    pass\n\ndef spare():\n    pass\n\nif __name__ == '__main__':\n    run()\n"),
        ("other.py", "def x():\n    pass\n"),
    ]);

    assert_eq!(
        found
            .iter()
            .map(|(_, code, name)| (*code, name.as_str()))
            .collect::<Vec<_>>(),
        [("UR011", "other"), ("UR001", "spare")]
    );
}

#[test]
fn without_roots_only_private_names_are_reported() {
    let found = high(&[
        ("lib/__init__.py", ""),
        (
            "lib/core.py",
            "def public():\n    pass\n\ndef _private():\n    pass\n",
        ),
    ]);

    assert_eq!(names(&found), ["_private"]);
}

#[test]
fn star_imports_and_dunder_all_count_as_uses() {
    let found = high(&[
        ("pyproject.toml", SCRIPT),
        (
            "app/__init__.py",
            "__all__ = ['listed']\n\ndef listed():\n    pass\n",
        ),
        ("app/names.py", "def starred():\n    pass\n"),
        (
            "app/cli.py",
            "from app.names import *\n\ndef main():\n    starred()\n",
        ),
    ]);

    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn an_attribute_on_an_unknown_value_keeps_a_same_named_function_for_review() {
    let all = findings(&[
        ("pyproject.toml", SCRIPT),
        ("app/__init__.py", ""),
        (
            "app/cli.py",
            "def handle():\n    pass\n\ndef main(obj):\n    obj.handle()\n",
        ),
    ]);

    assert_eq!(all.len(), 1);
    assert_eq!(
        (all[0].2.as_str(), all[0].3),
        ("handle", Confidence::Review)
    );
}

#[test]
fn a_nested_function_nobody_calls_is_reported_but_not_inside_a_dead_one() {
    let found = high(&[
        ("pyproject.toml", SCRIPT),
        ("app/__init__.py", ""),
        (
            "app/cli.py",
            "def main():\n    def inner():\n        pass\n\ndef dead():\n    def inner_of_dead():\n        pass\n    inner_of_dead()\n",
        ),
    ]);

    assert_eq!(names(&found), ["inner", "dead"]);
}

#[test]
fn an_empty_module_is_reported_but_not_an_empty_package_marker() {
    let found = high(&[
        ("pkg/__init__.py", ""),
        ("pkg/empty.py", "# nothing here\n"),
    ]);

    assert_eq!(
        found
            .iter()
            .map(|(path, code, _)| (path.as_str(), *code))
            .collect::<Vec<_>>(),
        [("pkg/empty.py", "UR012")]
    );
}

fn coded<'a>(found: &'a [(String, &'static str, String)]) -> Vec<(&'static str, &'a str)> {
    found
        .iter()
        .map(|(_, code, name)| (*code, name.as_str()))
        .collect()
}

const CLI: &str = "app/cli.py";

fn app(cli: &str) -> Vec<(String, &'static str, String)> {
    high(&[
        ("pyproject.toml", SCRIPT),
        ("app/__init__.py", ""),
        (CLI, cli),
    ])
}

#[test]
fn an_import_nothing_uses_is_reported() {
    let found = app(
        "from __future__ import annotations\nimport os\nimport json\nimport os.path as osp\nfrom typing import TYPE_CHECKING\n\nif TYPE_CHECKING:\n    from collections import OrderedDict\n\ndef main(x: 'OrderedDict'):\n    return json.dumps(x)\n",
    );

    assert_eq!(coded(&found), [("UR008", "os"), ("UR008", "osp")]);
}

#[test]
fn an_import_used_through_a_reexport_or_marked_as_one_is_not_reported() {
    let found = high(&[
        ("pyproject.toml", SCRIPT),
        ("app/__init__.py", ""),
        (
            "app/tools.py",
            "from json import dumps\nfrom os import sep as sep\n",
        ),
        (
            CLI,
            "from app.tools import dumps\n\ndef main():\n    return dumps(1)\n",
        ),
    ]);

    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn a_package_import_nothing_uses_is_only_for_review() {
    let all = findings(&[
        ("pyproject.toml", SCRIPT),
        ("app/__init__.py", "from json import dumps\n"),
        (CLI, "def main():\n    pass\n"),
    ]);

    assert_eq!(all.len(), 1);
    assert_eq!((all[0].1, all[0].3), ("UR008", Confidence::Review));
}

#[test]
fn noqa_and_our_own_comments_suppress_on_their_line() {
    let found = app(
        "import os  # noqa: F401\nimport re  # noqa\nimport sys  # unreached: ignore[UR008]\nimport json  # noqa: E501\n\ndef main():\n    pass\n",
    );

    assert_eq!(coded(&found), [("UR008", "json")]);
}

#[test]
fn a_local_nothing_reads_is_reported() {
    let found = app(
        "def main():\n    total = 1\n    used = 2\n    _ignored = 3\n    def inner():\n        return used\n    return inner\n",
    );

    assert_eq!(coded(&found), [("UR007", "total")]);
}

#[test]
fn unpacking_is_reported_only_when_no_name_is_used() {
    let all = findings(&[
        ("pyproject.toml", SCRIPT),
        ("app/__init__.py", ""),
        (
            CLI,
            "def main(pair, triple):\n    a, b = pair\n    x, y, z = triple\n    return a\n",
        ),
    ]);

    let summary: Vec<(&str, Confidence)> = all.iter().map(|f| (f.2.as_str(), f.3)).collect();
    assert_eq!(
        summary,
        [
            ("b", Confidence::Review),
            ("x", Confidence::High),
            ("y", Confidence::High),
            ("z", Confidence::High),
        ]
    );
}

#[test]
fn a_function_reading_its_locals_by_name_is_not_checked() {
    let found = app("def main():\n    name = 'x'\n    return locals()\n");

    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn an_unused_parameter_is_only_for_review_and_signatures_fixed_elsewhere_are_skipped() {
    let all = findings(&[
        ("pyproject.toml", SCRIPT),
        ("app/__init__.py", ""),
        (
            CLI,
            "import abc\n\nclass Base(abc.ABC):\n    @abc.abstractmethod\n    def run(self, job):\n        ...\n\n    def __exit__(self, kind, value, tb):\n        pass\n\n    def stop(self, reason, _why):\n        return self\n\ndef main():\n    base = Base()\n    base.run(1)\n    return base.stop(1, 2)\n",
        ),
    ]);

    let summary: Vec<(&str, &str, Confidence)> =
        all.iter().map(|f| (f.1, f.2.as_str(), f.3)).collect();
    assert_eq!(summary, [("UR009", "reason", Confidence::Review)]);
}

#[test]
fn code_after_return_or_under_if_false_never_runs() {
    let found = app(
        "def main(flag):\n    if flag:\n        return 1\n    else:\n        return 2\n    print('after')\n\ndef helper():\n    if False:\n        print('never')\n    return 1\n    helper()\n",
    );

    let lines: Vec<&str> = found.iter().map(|(_, code, _)| *code).collect();
    assert_eq!(lines, ["UR010", "UR001", "UR010", "UR010"]);
}

#[test]
fn imports_and_locals_inside_unused_code_are_not_reported_separately() {
    let found = app("def main():\n    pass\n\ndef dead():\n    import os\n    value = 1\n");

    assert_eq!(coded(&found), [("UR001", "dead")]);
}

#[test]
fn a_framework_registration_is_a_use_only_where_the_framework_is_imported() {
    let all = findings(&[
        ("pyproject.toml", SCRIPT),
        ("app/__init__.py", ""),
        ("app/api.py", "from fastapi import APIRouter\n\nrouter = APIRouter()\n\n@router.get('/')\ndef route():\n    pass\n"),
        ("app/other.py", "from something import router\n\n@router.get('/')\ndef lookalike():\n    pass\n"),
        (CLI, "import app.api\nimport app.other\n\ndef main():\n    return app\n"),
    ]);

    let summary: Vec<(&str, Confidence)> = all.iter().map(|f| (f.2.as_str(), f.3)).collect();
    assert_eq!(summary, [("lookalike", Confidence::Review)]);
}

#[test]
fn click_commands_and_pydantic_validators_are_registered() {
    let found = app(
        "import click\nfrom pydantic import BaseModel, field_validator\n\n@click.group()\ndef cli():\n    pass\n\n@cli.command()\ndef sub():\n    pass\n\nclass Item(BaseModel):\n    name: str\n\n    @field_validator('name')\n    def check(cls, value):\n        return value\n\ndef main():\n    return Item\n",
    );

    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn an_unused_model_is_reported_as_a_model_and_a_table_is_registered() {
    let found = app(
        "from pydantic import BaseModel\nfrom sqlmodel import SQLModel\n\nclass Unused(BaseModel):\n    x: int\n\nclass Hero(SQLModel, table=True):\n    id: int\n\nclass Legacy(SQLModel):\n    __tablename__ = 'legacy'\n\ndef main():\n    pass\n",
    );

    assert_eq!(coded(&found), [("UR014", "Unused")]);
}

#[test]
fn alembic_runs_its_migrations_by_convention() {
    let found = high(&[
        ("pyproject.toml", SCRIPT),
        ("app/__init__.py", ""),
        (CLI, "def main():\n    pass\n"),
        ("app/alembic/script.py.mako", ""),
        ("app/alembic/env.py", "from alembic import context\n\ncontext.configure()\n"),
        (
            "app/alembic/versions/1_init.py",
            "import os\n\nrevision = '1'\ndown_revision = None\n\ndef upgrade():\n    pass\n\ndef downgrade():\n    pass\n\ndef spare():\n    pass\n",
        ),
    ]);

    assert_eq!(coded(&found), [("UR008", "os"), ("UR001", "spare")]);
}

#[test]
fn a_method_is_used_only_where_something_calls_it() {
    let found = app(
        "class Store:\n    def __init__(self):\n        self.items = []\n\n    def add(self, item):\n        self._remember(item)\n\n    def _remember(self, item):\n        self.items.append(item)\n\n    def unused(self):\n        pass\n\n    @classmethod\n    def create(cls) -> 'Store':\n        return cls()\n\n\nclass Service:\n    def __init__(self, store: Store):\n        self.store = store\n\n    def run(self):\n        self.store.add(1)\n\n\ndef main():\n    Service(Store.create()).run()\n",
    );

    assert_eq!(coded(&found), [("UR003", "unused")]);
}

#[test]
fn self_returning_constructors_keep_the_subclass() {
    let found = app(
        "from typing import Self\n\nclass Base:\n    @classmethod\n    def load(cls) -> Self:\n        return cls()\n\nclass Child(Base):\n    def go(self):\n        pass\n\n    def spare(self):\n        pass\n\ndef main():\n    child = Child.load()\n    child.go()\n",
    );

    assert_eq!(coded(&found), [("UR003", "spare")]);
}

#[test]
fn framework_hooks_and_dunders_are_called_without_being_named() {
    let found = app(
        "import lightning\nfrom torch import nn\n\nclass Model(lightning.LightningModule):\n    def training_step(self, batch, index):\n        return self.net(batch)\n\n    def configure_optimizers(self):\n        pass\n\n    def saliency(self, x):\n        return x\n\n    def __repr__(self):\n        return 'Model'\n\nclass Net(nn.Module):\n    def forward(self, x):\n        return x\n\ndef main():\n    return Model(), Net()\n",
    );

    assert_eq!(coded(&found), [("UR003", "saliency")]);
}

#[test]
fn a_method_of_a_class_with_an_unknown_base_is_only_for_review() {
    let all = findings(&[
        ("pyproject.toml", SCRIPT),
        ("app/__init__.py", ""),
        (CLI, "from somelib import Plugin\n\nclass Mine(Plugin):\n    def on_event(self):\n        pass\n\ndef main():\n    return Mine()\n"),
    ]);

    let summary: Vec<(&str, &str, Confidence)> =
        all.iter().map(|f| (f.1, f.2.as_str(), f.3)).collect();
    assert_eq!(summary, [("UR003", "on_event", Confidence::Review)]);
}

#[test]
fn overrides_run_where_what_they_override_runs() {
    let found = app(
        "import abc\n\nclass Step(abc.ABC):\n    @abc.abstractmethod\n    def apply(self, x):\n        ...\n\n    def run(self, x):\n        return self.apply(x)\n\nclass Double(Step):\n    def apply(self, x):\n        return x * 2\n\n    def spare(self):\n        pass\n\ndef main():\n    step: Step = Double()\n    return step.run(1)\n",
    );

    assert_eq!(coded(&found), [("UR003", "spare")]);
}

#[test]
fn a_protocol_member_nothing_calls_is_reported_with_its_implementations() {
    let found = app(
        "from typing import Protocol\n\nclass Reader(Protocol):\n    def read(self) -> str: ...\n    def read_all(self) -> list: ...\n\nclass FileReader:\n    def read(self) -> str:\n        return ''\n\n    def read_all(self) -> list:\n        return []\n\nclass Job:\n    def __init__(self, reader: Reader):\n        self.reader = reader\n\n    def run(self):\n        return self.reader.read()\n\ndef main():\n    return Job(FileReader()).run()\n",
    );

    assert_eq!(
        coded(&found),
        [("UR005", "read_all"), ("UR005", "read_all")]
    );
}

#[test]
fn an_unread_property_or_provider_is_reported() {
    let found = app(
        "from functools import cached_property\n\nclass Reader:\n    def read(self):\n        pass\n\nclass Container:\n    @cached_property\n    def reader(self) -> Reader:\n        return Reader()\n\n    @cached_property\n    def spare_reader(self) -> Reader:\n        return Reader()\n\n    @property\n    def name(self):\n        return 'c'\n\n    @name.setter\n    def name(self, value):\n        pass\n\ndef main():\n    container = Container()\n    container.reader.read()\n",
    );

    assert_eq!(
        coded(&found),
        [("UR004", "spare_reader"), ("UR004", "name")]
    );
}

#[test]
fn test_class_methods_are_run_by_pytest() {
    let found = high(&[
        ("pkg/__init__.py", ""),
        ("tests/test_thing.py", "class TestThing:\n    def setup_method(self):\n        pass\n\n    def test_it(self):\n        self._helper()\n\n    def _helper(self):\n        pass\n\n    def _unused(self):\n        pass\n"),
    ]);

    assert_eq!(coded(&found), [("UR003", "_unused")]);
}

#[test]
fn getattr_on_self_keeps_every_method_for_review() {
    let all = findings(&[
        ("pyproject.toml", SCRIPT),
        ("app/__init__.py", ""),
        (CLI, "class Handler:\n    def handle(self, kind):\n        return getattr(self, 'on_' + kind)()\n\n    def on_start(self):\n        pass\n\ndef main():\n    Handler().handle('start')\n"),
    ]);

    let summary: Vec<(&str, Confidence)> = all.iter().map(|f| (f.2.as_str(), f.3)).collect();
    assert_eq!(summary, [("on_start", Confidence::Review)]);
}

#[test]
fn an_entry_point_class_is_used_with_its_public_methods() {
    let found = high(&[
        ("pyproject.toml", "[project.entry-points.\"app.plugins\"]\ncsv = \"app.plugins:CsvPlugin\"\n"),
        ("app/__init__.py", ""),
        ("app/plugins.py", "class CsvPlugin:\n    def load(self):\n        pass\n\n    def _private_unused(self):\n        pass\n"),
    ]);

    assert_eq!(coded(&found), [("UR003", "_private_unused")]);
}

#[test]
fn names_reassigned_from_themselves_resolve_in_linear_time() {
    // Each `frame = frame.step()` depends on every binding of `frame`: resolved naively, that is exponential.
    let steps = "    frame = frame.step()\n".repeat(40);
    let source = format!("class Frame:\n    def step(self) -> 'Frame':\n        return self\n\ndef main(frame: Frame):\n{steps}    return frame\n");
    let found = app(&source);

    assert!(found.is_empty(), "{found:?}");
}

const KEDRO_REGISTRY: &str = "from kedro.framework.project import find_pipelines\n\ndef register_pipelines():\n    return find_pipelines()\n";

#[test]
fn kedro_loads_its_settings_registry_and_pipelines_by_convention() {
    let found = high(&[
        ("pyproject.toml", "[tool.kedro]\npackage_name = \"proj\"\n"),
        ("src/proj/__init__.py", ""),
        ("src/proj/__main__.py", "def main():\n    pass\n\nif __name__ == '__main__':\n    main()\n"),
        ("src/proj/settings.py", "from kedro.config import OmegaConfigLoader\n\nCONFIG_LOADER_CLASS = OmegaConfigLoader\n"),
        ("src/proj/pipeline_registry.py", KEDRO_REGISTRY),
        ("src/proj/pipelines/__init__.py", ""),
        ("src/proj/pipelines/clean/__init__.py", "from .pipeline import create_pipeline  # NOQA\n"),
        (
            "src/proj/pipelines/clean/pipeline.py",
            "from kedro.pipeline import Node, Pipeline\nfrom .nodes import tidy\n\ndef create_pipeline(**kwargs):\n    return Pipeline([Node(tidy, 'raw', 'clean')])\n",
        ),
        ("src/proj/pipelines/clean/nodes.py", "def tidy(df):\n    return df\n\ndef unused_node(df):\n    return df\n"),
    ]);

    assert_eq!(
        found,
        [(
            "src/proj/pipelines/clean/nodes.py".to_owned(),
            "UR001",
            "unused_node".to_owned()
        )]
    );
}

#[test]
fn kedro_hook_implementations_are_called_by_kedro() {
    let found = high(&[
        ("pyproject.toml", ""),
        ("proj/__init__.py", ""),
        ("proj/settings.py", "from proj.hooks import Hooks\n\nHOOKS = (Hooks(),)\n"),
        ("proj/pipeline_registry.py", KEDRO_REGISTRY),
        (
            "proj/hooks.py",
            "from kedro.framework.hooks import hook_impl\n\nclass Hooks:\n    @hook_impl\n    def after_context_created(self, context):\n        pass\n\n    def unused(self):\n        pass\n",
        ),
    ]);

    assert_eq!(names(&found), ["unused"]);
}

#[test]
fn sphinx_reads_every_setting_in_conf_next_to_the_root_document() {
    let found = high(&[
        ("pyproject.toml", SCRIPT),
        ("app/__init__.py", ""),
        ("app/cli.py", "def main():\n    pass\n"),
        ("docs/index.rst", "Title\n=====\n"),
        (
            "docs/conf.py",
            "project = 'demo'\nextensions = []\n\ndef setup(app):\n    pass\n",
        ),
        ("scripts/conf.py", "unused = 1\n"),
    ]);

    assert_eq!(
        found,
        [("scripts/conf.py".to_owned(), "UR011", "conf".to_owned())]
    );
}

fn notebook(cells: &[&str]) -> String {
    let cells: Vec<String> = cells
        .iter()
        .map(|source| {
            format!(
                r#"{{"cell_type": "code", "execution_count": null, "metadata": {{}}, "outputs": [], "source": {}}}"#,
                serde_json::to_string(source).expect("a string")
            )
        })
        .collect();
    format!(
        r#"{{"cells": [{}], "metadata": {{"language_info": {{"name": "python"}}}}, "nbformat": 4, "nbformat_minor": 5}}"#,
        cells.join(", ")
    )
}

#[test]
fn a_notebook_runs_and_uses_what_it_imports() {
    let explore = notebook(&[
        "%matplotlib inline\nimport os\nfrom app.features import add_ratio",
        "df = add_ratio(1)\nresult = df\n\ndef plot(x):\n    return x",
    ]);
    let found = high(&[
        ("pyproject.toml", SCRIPT),
        ("app/__init__.py", ""),
        ("app/cli.py", "def main():\n    pass\n"),
        (
            "app/features.py",
            "def add_ratio(df):\n    return df\n\ndef unused():\n    pass\n",
        ),
        ("notebooks/explore.ipynb", &explore),
    ]);

    assert_eq!(
        found,
        [
            ("app/features.py".to_owned(), "UR001", "unused".to_owned()),
            (
                "notebooks/explore.ipynb".to_owned(),
                "UR008",
                "os".to_owned()
            ),
            (
                "notebooks/explore.ipynb".to_owned(),
                "UR001",
                "plot".to_owned()
            ),
        ]
    );
}

#[test]
fn a_notebook_finding_is_placed_in_its_cell() {
    let dir = tempfile::tempdir().expect("temp dir");
    let root = fs::canonicalize(dir.path()).expect("canonical root");
    fs::write(
        root.join("explore.ipynb"),
        notebook(&["x = 1", "import os\nimport sys\nsys.exit()"]),
    )
    .expect("write notebook");

    let report =
        check(std::slice::from_ref(&root), &crate::Config::default()).expect("the check runs");

    let placed: Vec<_> = report
        .findings
        .iter()
        .map(|f| (f.rule.code(), f.cell, f.line, f.column))
        .collect();
    assert_eq!(placed, [("UR008", Some(2), 1, 8)]);
}

/// Write `files` under a fresh project root, returning the directory and the root.
fn project(files: &[(&str, &str)]) -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().expect("temp dir");
    let root = fs::canonicalize(dir.path()).expect("canonical root");
    for (relative, text) in files {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().expect("has a parent")).expect("create directories");
        fs::write(path, text).expect("write file");
    }
    (dir, root)
}

fn named(report: &crate::Report) -> Vec<(&'static str, &str)> {
    report
        .findings
        .iter()
        .filter(|finding| finding.confidence == Confidence::High)
        .map(|finding| {
            (
                finding.rule.code(),
                finding.name.as_deref().unwrap_or_default(),
            )
        })
        .collect()
}

const PYPROJECT_SETTINGS: &str = "[project.scripts]\ncli = \"app.cli:main\"\n\n[tool.unreached]\nexclude = [\"app/generated/\"]\nroots = [\"app.jobs:nightly\"]\nignore = [\"UR006\"]\n\n[tool.unreached.per-file-ignores]\n\"app/legacy.py\" = [\"UR001\"]\n\n[[tool.unreached.catalogues]]\nname = \"Scheduler\"\nmodules = [\"scheduler\"]\nregisters = [\"every\"]\n";

#[test]
fn pyproject_settings_add_roots_catalogues_and_leave_out_files_and_rules() {
    let (_dir, root) = project(&[
        ("pyproject.toml", PYPROJECT_SETTINGS),
        ("app/__init__.py", ""),
        ("app/cli.py", "from app import legacy\nUNUSED = 1\n\ndef main():\n    return legacy\n"),
        ("app/generated/__init__.py", "def generated():\n    pass\n"),
        ("app/legacy.py", "def old():\n    pass\n"),
        (
            "app/jobs.py",
            "from scheduler import every\n\n@every('1h')\ndef hourly():\n    pass\n\ndef nightly():\n    pass\n\ndef unused():\n    pass\n",
        ),
    ]);
    let config = crate::Config::load(&root).expect("valid settings");

    let report = check(std::slice::from_ref(&root), &config).expect("the check runs");

    assert_eq!(named(&report), [("UR001", "unused")]);
    assert_eq!(report.files, 4, "the excluded file is not read");
}

#[test]
fn library_mode_keeps_public_names_even_with_tests() {
    let files = [
        ("pyproject.toml", "[tool.unreached]\nmode = \"library\"\n"),
        ("lib/__init__.py", ""),
        (
            "lib/api.py",
            "def public():\n    pass\n\ndef _private():\n    pass\n",
        ),
        ("tests/test_api.py", "def test_nothing():\n    pass\n"),
    ];
    let (_dir, root) = project(&files);
    let config = crate::Config::load(&root).expect("valid settings");

    let report = check(std::slice::from_ref(&root), &config).expect("the check runs");

    assert_eq!(named(&report), [("UR001", "_private")]);
}

#[test]
fn a_baseline_leaves_out_what_it_records_wherever_it_moves() {
    let (_dir, root) = project(&[
        ("pyproject.toml", SCRIPT),
        ("app/__init__.py", ""),
        (
            "app/cli.py",
            "def main():\n    pass\n\ndef old():\n    pass\n",
        ),
    ]);
    let before = check(std::slice::from_ref(&root), &crate::Config::default()).expect("runs");
    fs::write(
        root.join("unreached-baseline.json"),
        crate::baseline(&root, &before.findings),
    )
    .expect("write baseline");
    fs::write(
        root.join("app/cli.py"),
        "def main():\n    pass\n\n\ndef new():\n    pass\n\ndef old():\n    pass\n",
    )
    .expect("edit");
    let config = crate::Config {
        baseline: Some("unreached-baseline.json".into()),
        ..crate::Config::default()
    };

    let after = check(std::slice::from_ref(&root), &config).expect("runs");

    assert_eq!(named(&after), [("UR001", "new")]);
    assert_eq!(after.baselined, 1);
}

#[test]
fn coverage_marks_what_ran_and_refuses_stale_data() {
    let (_dir, root) = project(&[
        ("pyproject.toml", SCRIPT),
        ("app/__init__.py", ""),
        (
            "app/cli.py",
            "def main():\n    pass\n\ndef never():\n    return 1\n\ndef ran():\n    return 2\n",
        ),
    ]);
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
    fs::File::options()
        .write(true)
        .open(root.join("app/cli.py"))
        .and_then(|file| file.set_modified(old))
        .expect("age the source");
    fs::write(
        root.join("coverage.json"),
        r#"{"files": {"app/cli.py": {"executed_lines": [1, 4, 7, 8]}}}"#,
    )
    .expect("write coverage");
    let config = crate::Config {
        coverage: Some("coverage.json".into()),
        ..crate::Config::default()
    };

    let report = check(std::slice::from_ref(&root), &config).expect("fresh data is used");

    let marked: Vec<_> = report
        .findings
        .iter()
        .map(|f| (f.name.as_deref().unwrap_or_default(), f.ran, f.confidence))
        .collect();
    assert_eq!(
        marked,
        [
            ("never", Some(false), Confidence::High),
            ("ran", Some(true), Confidence::Review),
        ]
    );
    fs::write(root.join("app/cli.py"), "def main():\n    pass\n").expect("edit the source");
    let error = check(std::slice::from_ref(&root), &config).expect_err("stale data is refused");
    assert!(error.0.contains("app/cli.py"), "{error}");
}

#[test]
fn explain_gives_the_path_from_a_root_or_what_refers_to_unused_code() {
    let (_dir, root) = project(&[
        ("pyproject.toml", SCRIPT),
        ("app/__init__.py", ""),
        (
            "app/cli.py",
            "from app.core import helper\n\ndef main():\n    helper()\n",
        ),
        (
            "app/core.py",
            "def helper():\n    pass\n\ndef dead():\n    leaf()\n\ndef leaf():\n    pass\n",
        ),
    ]);
    let config = crate::Config::default();
    let paths = std::slice::from_ref(&root);

    let used = crate::explain(paths, &config, "app.core.helper").expect("runs");
    let unused = crate::explain(paths, &config, "leaf").expect("runs");

    assert_eq!(used.len(), 1);
    assert_eq!(used[0].status, crate::Status::Used);
    let steps: Vec<&str> = used[0].path.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(steps, ["app.cli.main", "app.core.helper"]);
    assert!(used[0]
        .root
        .as_deref()
        .is_some_and(|why| why.contains("app.cli:main")));
    assert_eq!(unused[0].status, crate::Status::Unused);
    let users: Vec<(&str, crate::Status)> = unused[0]
        .users
        .iter()
        .map(|s| (s.name.as_str(), s.status))
        .collect();
    assert_eq!(users, [("app.core.dead", crate::Status::Unused)]);
}

#[test]
fn the_share_decided_counts_what_is_only_reached_by_name() {
    let (_dir, root) = project(&[
        ("pyproject.toml", SCRIPT),
        ("app/__init__.py", ""),
        (
            "app/cli.py",
            "def main(obj):\n    obj.maybe()\n\nclass Thing:\n    def maybe(self):\n        pass\n",
        ),
    ]);

    let report = check(std::slice::from_ref(&root), &crate::Config::default()).expect("runs");

    // Modules app and app.cli, main, Thing and Thing.maybe: only `maybe` is reached by name alone.
    assert_eq!((report.decided, report.definitions), (4, 5));
}

#[test]
fn a_baseline_file_does_not_keep_alive_what_it_records() {
    let (_dir, root) = project(&[
        ("pyproject.toml", SCRIPT),
        ("app/__init__.py", ""),
        (
            "app/cli.py",
            "def main():\n    pass\n\ndef old():\n    pass\n",
        ),
        (
            "unreached-baseline.json",
            r#"{"version": 1, "findings": [{"path": "app/cli.py", "code": "UR001", "name": "old"}]}"#,
        ),
    ]);

    let report = check(std::slice::from_ref(&root), &crate::Config::default()).expect("runs");

    assert_eq!(named(&report), [("UR001", "old")]);
}

#[test]
fn a_nested_class_is_only_for_review_when_a_library_may_read_it() {
    let found = findings(&[
        ("pyproject.toml", SCRIPT),
        ("app/__init__.py", ""),
        (
            "app/cli.py",
            "from somelib import Base\n\nclass Open(Base):\n    class Meta(Base.Meta):\n        pass\n\nclass Closed:\n    class Meta:\n        pass\n\ndef main():\n    return Open, Closed\n",
        ),
    ]);

    assert_eq!(
        found.iter().map(|f| (f.1, f.3)).collect::<Vec<_>>(),
        [("UR002", Confidence::Review), ("UR002", Confidence::High)]
    );
}

#[test]
fn pandera_and_pydantic_read_a_models_config() {
    let found = findings(&[
        ("pyproject.toml", SCRIPT),
        ("app/__init__.py", ""),
        (
            "app/cli.py",
            "import pandera.pandas as pa\nfrom pydantic import BaseModel\n\nclass Frame(pa.DataFrameModel):\n    class Config(pa.DataFrameModel.Config):\n        strict = True\n\n    @pa.check('age')\n    def positive(cls, age):\n        return age > 0\n\nclass Row(BaseModel):\n    class Config:\n        frozen = True\n\n    class Dead:\n        pass\n\ndef main():\n    return Frame, Row\n",
        ),
    ]);

    let reported: Vec<_> = found
        .iter()
        .filter(|f| f.1 != "UR009")
        .map(|f| (f.2.as_str(), f.3))
        .collect();
    assert_eq!(reported, [("Dead", Confidence::High)]);
}

#[test]
fn a_nested_class_overriding_a_used_one_is_used() {
    let found = app(
        "class Base:\n    class Meta:\n        pass\n\n    def meta(self):\n        return self.Meta\n\nclass Child(Base):\n    class Meta:\n        pass\n\ndef main():\n    return Child().meta()\n",
    );

    assert_eq!(names(&found), [""; 0]);
}

#[test]
fn pytest_bdd_runs_the_steps_it_registers() {
    let found = findings(&[
        ("pyproject.toml", SCRIPT),
        (
            "tests/test_steps.py",
            "from pytest_bdd import given, parsers, scenarios, then, when\n\nscenarios('x.feature')\n\n@given('a', target_fixture='thing')\ndef a_thing():\n    return 1\n\n@when(parsers.parse('b {n:d}'))\ndef b_step(thing, n):\n    return thing + n\n\n@then('c')\ndef c_step(thing):\n    assert thing\n",
        ),
    ]);

    assert_eq!(found, []);
}

/// A project whose `template/code` directory mirrors its own modules, marked as a project by `marker`.
fn mirrored(marker: (&str, &str), extra: &[(&str, &str)]) -> Vec<(String, &'static str, String)> {
    let main = "from src.app.data import load\n\nif __name__ == '__main__':\n    load()\n";
    let mut files = vec![
        ("pyproject.toml", ""),
        ("src/app/__init__.py", ""),
        ("src/app/main.py", main),
        ("src/app/data.py", "def load():\n    pass\n"),
        ("template/code/src/app/__init__.py", ""),
        ("template/code/src/app/main.py", main),
        (
            "template/code/src/app/data.py",
            "def load():\n    pass\n\ndef leftover():\n    pass\n",
        ),
        marker,
    ];
    files.extend(extra);
    high(&files)
}

#[test]
fn a_nested_project_imports_its_own_modules() {
    for marker in [
        "template/code/pyproject.toml",
        "template/code/pyproject.toml.jinja",
    ] {
        let found = mirrored((marker, ""), &[]);

        assert_eq!(
            found,
            [(
                "template/code/src/app/data.py".to_owned(),
                "UR001",
                "leftover".to_owned()
            )],
            "{marker}"
        );
    }
}

#[test]
fn a_template_uses_what_its_unrendered_files_name() {
    let cli = ("template/code/src/app/cli.py", "def start():\n    pass\n");
    let marker = "template/code/pyproject.toml.jinja";
    let script = "[project]\nname = {{ name }}\n[project.scripts]\ncli = \"src.app.cli:start\"\n";

    assert!(names(&mirrored((marker, ""), &[cli])).contains(&"app.cli"));
    assert!(!names(&mirrored((marker, script), &[cli])).contains(&"app.cli"));
    let python = (
        "template/code/src/app/run.py.jinja",
        "from src.app.cli import start\n\nstart()\n",
    );
    assert!(!names(&mirrored((marker, ""), &[cli, python])).contains(&"app.cli"));
}
