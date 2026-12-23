"""One line for the daily report."""
from .money import format_cents


def summary_line(store, token):
    data = store.summary(token)
    return f"open={data['open']} cancelled={data['cancelled']} revenue={format_cents(data['revenue'])}"
