"""Amounts are integer cents."""


def half_up(value, divisor):
    """value / divisor rounded to the nearest integer, halves up. Non-negative values only."""
    return (2 * value + divisor) // (2 * divisor)


def order_total(lines, discount=0):
    """Rounds once, after the discount of the whole order."""
    return half_up(sum(line['qty'] * line['cents'] for line in lines) * (100 - discount), 100)


def format_cents(cents):
    """1250000 -> '12,500.00'."""
    return f'{cents // 100:,}.{cents % 100:02d}'
