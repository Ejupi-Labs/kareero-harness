"""Classify complete retained RGB regions without changing native sampling."""

import math

from capture_order import Unavailable


PANEL = (212, 92, 47)
BLANK_CLIENT = 'BLANK_CLIENT'
STATIC = ('EXACT_STATIC', 'STATIC_CLIENT_RGB_DIFFERS')
REGIONS = (BLANK_CLIENT, *STATIC, 'EMPTY_PANEL', 'DIFFERENT_REGISTERED_REGION',
           'FLAT_UNREGISTERED_REGION', 'UNREGISTERED_REGION', 'UNAVAILABLE')


def pixel(surface, x, y):
    offset = y * surface.stride + 4 * x
    blue, green, red = surface.root_bytes[offset:offset+3]
    return red, green, blue


def perimeter(surface, x, y, width, dpr, canvas):
    """Use the same interior and exterior patches as logo-review.mjs."""
    client = surface.before.client

    def patch(cx, cy, color):
        cx, cy = math.floor(cx), math.floor(cy)
        if not (client.x+1 <= cx < client.x+client.width-1 and client.y+1 <= cy < client.y+client.height-1):
            return False
        return sum(all(abs(actual-expected) <= 4 for actual, expected in zip(pixel(surface,xx,yy),color))
                   for yy in (cy-1,cy,cy+1) for xx in (cx-1,cx,cx+1)) >= 7

    for fraction in (.25,.5,.75):
        cx, cy = x+fraction*width, y+fraction*width
        points = ((cx,y+.04*width,PANEL),(cx,y+.96*width,PANEL),
                  (x+.04*width,cy,PANEL),(x+.96*width,cy,PANEL),
                  (cx,y-2*dpr,canvas),(cx,y+width+2*dpr,canvas),
                  (x-2*dpr,cy,canvas),(x+width+2*dpr,cy,canvas))
        if not all(patch(*point) for point in points):
            return False
    return True


def rgb_rows(surface, rectangle):
    if not surface.before.client.contains(rectangle):
        raise Unavailable('REGION_UNBOUND')
    raw = memoryview(surface.root_bytes)
    for y in range(rectangle.y,rectangle.y+rectangle.height):
        start = y*surface.stride+4*rectangle.x
        row = bytes(raw[start:start+4*rectangle.width])
        yield row[2::4],row[1::4],row[::4]


def flat(rows):
    rows = iter(rows)
    first = next(rows)
    expected = tuple(channel[:1]*len(channel) for channel in first)
    return first == expected and all(row==expected for row in rows)


def same_rgb(earlier, later, rectangle):
    return all(a==b for a,b in zip(rgb_rows(earlier,rectangle),rgb_rows(later,rectangle),strict=True))


def blank_panel(surface,x,y,width,canvas):
    # No marks are permitted in the interior or boundary-straddling pixels.
    for yy in range(math.floor(y),math.ceil(y+width)):
        for xx in range(math.floor(x),math.ceil(x+width)):
            color = pixel(surface,xx,yy)
            if x <= xx and xx+1 <= x+width and y <= yy and yy+1 <= y+width:
                if color != PANEL:
                    return False
            elif color not in (PANEL,canvas):
                return False
    return True


def classify_region(surface,reference,rectangle,geometry,dpr,canvas):
    client = surface.before.client
    contour = perimeter(surface,*geometry,dpr,canvas)
    if contour and same_rgb(surface,reference,rectangle):
        return 'EXACT_STATIC' if same_rgb(surface,reference,client) else 'STATIC_CLIENT_RGB_DIFFERS'
    if flat(rgb_rows(surface,client)):
        return BLANK_CLIENT
    if contour:
        # A registered empty panel gives no evidence about the rest of the client.
        return 'EMPTY_PANEL' if blank_panel(surface,*geometry,canvas) else 'DIFFERENT_REGISTERED_REGION'
    return 'FLAT_UNREGISTERED_REGION' if flat(rgb_rows(surface,rectangle)) else 'UNREGISTERED_REGION'


def observe_logo_samples(first, later, reference, retained, surfaces, mapping, dpr, canvas):
    # The caller already proved the exact reference with the pinned static
    # master. Require its perimeter before reusing its native pixel geometry.
    rectangle = reference.logo_on_root
    x,y,width = mapping
    geometry = (rectangle.x+x,rectangle.y+y,width)
    if not perimeter(later,*geometry,dpr,canvas):
        return None
    by_index = {surface.acquisition.index:surface for surface in surfaces}
    if len(by_index) != len(surfaces):
        return None
    classes = []
    for capture in retained[first.index:later.acquisition.index+1]:
        sample = by_index.get(capture.index)
        verdict = 'UNAVAILABLE'
        if sample and sample.acquisition is capture:
            try:
                sample.require_sample_scope(reference.owner)
                for _ in sample.client_rows():
                    pass
                if ((sample.before.client,sample.before.root,sample.format) ==
                        (later.before.client,later.before.root,later.format)
                        and later.before.client.contains(rectangle)):
                    verdict = classify_region(sample,later,rectangle,geometry,dpr,canvas)
            except Unavailable:
                pass
        classes.append(verdict)
    if not classes or classes[-1] != 'EXACT_STATIC':
        return None
    return {'startIndex':first.index,'classes':classes}


def first_visible_index(logo):
    if logo is None:
        return None
    for offset, region in enumerate(logo['classes']):
        if region != BLANK_CLIENT:
            return logo['startIndex']+offset if region in STATIC else None
    return None


def valid_logo_samples(logo, sample_count, early_count):
    return (isinstance(logo,dict) and set(logo)=={'startIndex','classes'}
            and type(logo['startIndex']) is int and 1 <= logo['startIndex'] <= early_count
            and isinstance(logo['classes'],list) and len(logo['classes']) == sample_count-logo['startIndex']
            and bool(logo['classes']) and logo['classes'][-1]=='EXACT_STATIC'
            and all(region in REGIONS for region in logo['classes']))
