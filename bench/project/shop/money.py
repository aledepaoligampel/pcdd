"""Amounts are integer cents."""


def half_up(value, divisor):
    """value / divisor rounded to the nearest integer, halves up. Non-negative values only."""
    return (2 * value + divisor) // (2 * divisor)


def line_total(qty, cents, discount):
    return half_up(qty * cents * (100 - discount), 100)


def order_total(lines, discount=0):
    return sum(line_total(line['qty'], line['cents'], discount) for line in lines)


def format_cents(cents):
    """1250 -> '12.50'. Every place that shows an amount uses it."""
    return f'{cents // 100}.{cents % 100:02d}'
