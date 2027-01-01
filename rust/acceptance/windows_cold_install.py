"""Pass the generated output root through to the shared cold installer."""


def run(recipe, sources, home, host, role, pin, output):
    return recipe['install'](sources / 'core', home, host, role, pin, output)
