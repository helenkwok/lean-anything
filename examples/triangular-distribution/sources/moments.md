# Triangular service-time moments

The mean, second moment, and variance below are the closed forms for a triangular service time with minimum a, mode c, and maximum b, where a is less than c and c is less than b. They are the moment formulas used to check a three-point service-time estimate.

## 1. Density

1.1 The rising piece from the minimum to the mode must be 2 (x - a) / ((b - a) (c - a)), and the checked minimum is 1 minute.

1.2 The falling piece from the mode to the maximum must be 2 (b - x) / ((b - a) (b - c)), and the checked mode is 2 minutes.

## 2. Moments

2.1 The mean must equal (a + b + c) / 3.

2.2 The second moment must equal (a^2 + b^2 + c^2 + ab + ac + bc) / 6.

2.3 The variance must equal (a^2 + b^2 + c^2 - ab - ac - bc) / 18, and the checked maximum is 4 minutes.
