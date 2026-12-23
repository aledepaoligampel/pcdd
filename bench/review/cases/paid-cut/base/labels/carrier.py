"""The carrier's client. The real one lives outside this project; this one is for tests and local use."""


class CarrierTimeout(Exception):
    """No answer: the carrier may or may not have issued the label."""


class LocalCarrier:
    def __init__(self):
        self.numbers = {}
        self.silent = False  # when True it issues the label and the answer is lost

    def issue(self, reference, data):
        number = self.numbers.setdefault(reference, f'L{len(self.numbers) + 1:06d}')
        if self.silent:
            raise CarrierTimeout()
        return number

    def find(self, reference):
        return self.numbers.get(reference)
