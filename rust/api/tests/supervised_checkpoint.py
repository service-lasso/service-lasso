"""Orchestrate a held fixture before supervised-crash comparison."""


class Checkpoint:
    def __init__(self, owner, binaries, marker_path, processes_type, marker_type, full_tree, same_tree):
        self.processes = processes_type(owner, binaries)
        self.marker = None
        self.full_tree = full_tree
        self.same_tree = same_tree
        self.settled = False
        try:
            self.marker = marker_type(marker_path)
        except BaseException:
            self.processes.close()
            raise

    def settle(self, deadline):
        self.processes.wait(deadline)
        self.marker.verify(b"")
        self.settled = True

    def capture(self, workspace):
        if not self.settled:
            raise RuntimeError("fixture retirement unavailable")
        self.marker.verify(b"")
        before = self.full_tree(workspace)
        self.marker.verify(b"")
        return before

    def compare(self, before, workspace):
        if not self.settled:
            raise RuntimeError("fixture retirement unavailable")
        self.marker.verify(b"")
        self.same_tree(before, self.full_tree(workspace))
        self.marker.verify(b"")

    def close(self):
        try:
            if self.marker is not None:
                self.marker.close()
                self.marker = None
        finally:
            self.processes.close()
