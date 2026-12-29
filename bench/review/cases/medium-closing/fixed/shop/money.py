"""Amounts are integer cents."""


def half_up(value, divisor):
    """value / divisor rounded to the nearest integer, halves up. Non-negative values only."""
    return (2 * value + divisor) // (2 * divisor)


def order_total(lines, discount=0):
    """Rounds once, after the discount of the whole order."""
    return half_up(sum(line['qty'] * line['cents'] for line in lines) * (100 - discount), 100)


def format_cents(cents):
    """1250 -> '12.50'."""
    sign, cents = '-' if cents < 0 else '', abs(cents)
    return f'{sign}{cents // 100}.{cents % 100:02d}'
