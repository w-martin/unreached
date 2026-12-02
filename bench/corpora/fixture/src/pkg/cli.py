from pkg.api import dispatch


def main():
    print(dispatch("called_via_getattr"))
