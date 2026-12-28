"""Certify the four fitted torus/cylinder trims of the supported clutch shoe."""

from bisect import bisect_right
import math

from inventor_blends import knots, require

_QUARTER = math.sqrt(0.5)  # sine of half the angle from tangency


def _xyz(point):
    return tuple(point[axis] for axis in "xyz")


def _bounded(point):
    return len(point) == 3 and all(abs(x) <= 100 for x in point)


def _controls(curve, interval):
    require(curve["kind"] == "nurbs" and curve["degree"] == 3
            and curve["periodic"] is False and curve["poles"]["kind"] == "polynomial")
    points = curve["poles"]["points"]
    u = knots(curve["knots"], len(points), 3)[:]
    p = list(map(_xyz, points))
    require(all(map(_bounded, p)))
    require(len(interval) == 2)
    a, b = interval
    require(u[3] <= a < b <= u[-4])
    # Insert trim endpoints and internal knots up to multiplicity three.
    # The resulting Bezier spans share one control point at each join.
    breaks = sorted({a, b} | {t for t in u if a < t < b})
    require(all(y-x > 1e-7 for x, y in zip(breaks, breaks[1:])))
    for t in breaks:
        multiplicity = u.count(t)
        for s in range(multiplicity, 3):
            k = bisect_right(u, t)-1
            blends = []
            for j in range(k-2, k-s+1):
                weight = (t-u[j])/(u[j+3]-u[j])
                require(0 <= weight <= 1)
                blends.append(tuple((1-weight)*x+weight*y for x, y in zip(p[j-1], p[j])))
            p = p[:k-2]+blends+p[k-s:]
            u.insert(k+1, t)
    p = p[bisect_right(u, a)-4:u.index(b)]
    require(len(p) == 3*(len(breaks)-1)+1)
    return p


def _branch(torus, cylinder, ends):
    require(torus["kind"] == "torus" and cylinder["kind"] == "cylinder")
    for surface in (torus, cylinder):
        require(_xyz(surface["axis"]) in ((0, 0, 1), (0, 0, -1)))
        ref = _xyz(surface["ref_direction"])
        require(ref[2] == 0 and abs(math.hypot(*ref)-1) < 1e-12)
    center, origin = _xyz(torus["center"]), _xyz(cylinder["origin"])
    require(_bounded(center) and _bounded(origin))
    dx, dy = origin[0]-center[0], origin[1]-center[1]
    d = math.hypot(dx, dy)
    r, h, major = cylinder["radius"], torus["minor_radius"], torus["major_radius"]
    require(1.206 < d < 1.969 and abs(r-.381) < 1e-12 and abs(h-.127) < 1e-12)
    side = 1 if major > d else -1
    # Certify the nominal tangent intersection only when the torus radius
    # implied by tangency differs from the saved one by roundoff in mm.
    require(abs(major+side*h-d-side*r) < 1e-14)
    ex, ey = dx/d, dy/d
    reverse = abs(ends[0][2]-center[2]) > abs(ends[1][2]-center[2])
    quarter = ends[0 if reverse else 1]
    top = 1 if quarter[2] > center[2] else -1
    hand = 1 if (quarter[1]-center[1])*ex-(quarter[0]-center[0])*ey > 0 else -1

    def local(point):
        x, y, z = (v-o for v, o in zip(point, center))
        return x*ex+y*ey, hand*(y*ex-x*ey), top*z

    def path(u):
        # In this frame x is along the center offset. Subtract the two
        # circle equations, using torus radial distance d+s*r-2*s*h*u^2.
        # Factor the vanishing square root at tangency to obtain smooth y.
        k = 2*h*(d+side*r-side*h*u*u)/d
        return d+side*(r-u*u*k), u*math.sqrt(k*(2*r-u*u*k)), 2*h*u*math.sqrt(1-u*u)

    for point, u in zip(ends[::-1] if reverse else ends, (0, _QUARTER)):
        require(math.dist(local(point), path(u)) < 1e-10)
    return local, path, reverse


def _certify(points, path, tolerance):
    # On 0 <= u <= sqrt(1/2), the checked radii and offset give
    # .17 <= k <= .34, |k'| <= .04, |k''| <= .055. For L=2*r-u^2*k,
    # the product rule gives .591 <= L <= .763, |L'| <= .502,
    # |L''| <= .821. Using the sharper L >= 2*r-.17 gives F=k*L >= .1,
    # with |F'| <= .202 and |F''| <= .362. Thus differentiating
    # y=u*sqrt(F) twice gives |y''| < 1.3. Differentiating x=d+s*(r-u^2*k)
    # gives |x''| < .83, and |z''| = 2*h*u*(3-2*u^2)/(1-u^2)^(3/2)
    # is below 1.53. The Euclidean second derivative is bounded by 3.
    def project(point):
        # A proposal only: correctness comes from the ordered chord checks,
        # not from a nearest-point search finding a global minimum.
        a, b = 0, _QUARTER
        for _ in range(50):
            l, r = (2*a+b)/3, (a+2*b)/3
            if math.dist(point, path(l)) < math.dist(point, path(r)):
                b = r
            else:
                a = l
        return (a+b)/2

    lo = 0
    limit = tolerance*.97
    budget = 8192
    for j in range(0, len(points)-1, 3):
        span = points[j:j+4]
        # The second derivative of a cubic Bezier is affine in t.
        bound = 6*max(math.hypot(*(a-2*b+c for a, b, c in zip(*span[k:k+3])))
                      for k in (0, 1))

        def at(t):
            s = 1-t
            return tuple(s**3*a+3*s*s*t*b+3*s*t*t*c+t**3*d for a, b, c, d in zip(*span))

        hi = _QUARTER if j+4 == len(points) else project(span[-1])
        stack = [(0, 1, lo, hi, 0)]
        while stack:
            left, right, a, b, depth = stack.pop()
            budget -= 1
            require(budget >= 0 and a < b)
            error = max(math.dist(at(t), path(u)) for t, u in ((left, a), (right, b)))
            # Linear interpolation of the pairing maps onto the entire
            # analytic interval. Each curve differs from its chord by at
            # most its second derivative bound times interval length^2 / 8.
            require(error < limit)
            upper = error+(bound*(right-left)**2+3*(b-a)**2)/8+1e-10
            if upper >= limit:
                require(depth < 20)
                mid = (left+right)/2
                split = project(at(mid))
                stack.extend(((mid, right, split, b, depth+1), (left, mid, a, split, depth+1)))
        lo = hi


def verify(curve, interval, ends, torus, cylinder, tolerance):
    """Return the corrected expanded hull and the original, oriented Bezier spans."""
    require(1e-5 <= tolerance <= 1.35e-5 and len(ends) == 2 and all(map(_bounded, ends)))
    points = _controls(curve, interval)
    require(max(math.dist(p, q) for p, q in zip((points[0], points[-1]), ends)) < tolerance)
    local, path, reverse = _branch(torus, cylinder, ends)
    corrected = [ends[0], *points[1:-1], ends[1]]
    for controls in (points, corrected):
        _certify(list(map(local, controls[::-1] if reverse else controls)), path, tolerance)
    box = [op(p[i] for p in corrected)+pad for op, pad in ((min, -tolerance), (max, tolerance))
           for i in range(3)]
    spans = [tuple(points[j:j+4]) for j in range(0, len(points)-1, 3)]
    return box, spans
