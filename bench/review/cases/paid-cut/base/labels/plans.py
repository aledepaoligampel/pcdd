"""Plans: labels per period and monthly price in dollars. None means no limit, or no public price."""
from collections import namedtuple

Plan = namedtuple('Plan', 'name quota price')
PLANS = {
    'free': Plan('Free', 100, 0),
    'basic': Plan('Basic', 1000, 15),
    'pro': Plan('Pro', 10000, 60),
    'unlimited': Plan('Unlimited', None, None),
}
