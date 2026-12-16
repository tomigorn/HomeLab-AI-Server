"""
title: Date and calculator
description: Today's date and time (time zone Europe/Zurich unless asked) and an exact calculator for arithmetic. Local only: nothing leaves the box.
version: 1.0.0
"""

import ast
import math
import operator
from datetime import datetime, timezone
from zoneinfo import ZoneInfo, ZoneInfoNotFoundError

HOME_ZONE = "Europe/Zurich"
MAX_EXPR = 300
MAX_POWER = 10000
MAX_FACTORIAL = 1000
MAX_DIGITS = 1000


def now() -> datetime:
    return datetime.now(timezone.utc)


OPS = {
    ast.Add: operator.add,
    ast.Sub: operator.sub,
    ast.Mult: operator.mul,
    ast.Div: operator.truediv,
    ast.FloorDiv: operator.floordiv,
    ast.Mod: operator.mod,
    ast.Pow: operator.pow,
}
UNARY = {ast.UAdd: operator.pos, ast.USub: operator.neg}


def _factorial(n):
    if n != int(n) or not 0 <= n <= MAX_FACTORIAL:
        raise ValueError(f"factorial only for whole numbers 0..{MAX_FACTORIAL}")
    return math.factorial(int(n))


FUNCS = {
    "sqrt": math.sqrt, "exp": math.exp, "log": math.log, "log10": math.log10, "log2": math.log2,
    "sin": math.sin, "cos": math.cos, "tan": math.tan, "asin": math.asin, "acos": math.acos, "atan": math.atan,
    "abs": abs, "round": round, "min": min, "max": max, "floor": math.floor, "ceil": math.ceil, "factorial": _factorial,
}
CONSTS = {"pi": math.pi, "e": math.e}


def _eval(node):
    if isinstance(node, ast.Expression):
        return _eval(node.body)
    if isinstance(node, ast.Constant) and type(node.value) in (int, float):
        return node.value
    if isinstance(node, ast.Name) and node.id in CONSTS:
        return CONSTS[node.id]
    if isinstance(node, ast.UnaryOp) and type(node.op) in UNARY:
        return UNARY[type(node.op)](_eval(node.operand))
    if isinstance(node, ast.BinOp) and type(node.op) in OPS:
        left, right = _eval(node.left), _eval(node.right)
        if isinstance(node.op, ast.Pow) and (abs(right) > MAX_POWER or (abs(left) > 1 and abs(right) * math.log10(abs(left)) > MAX_DIGITS)):
            raise ValueError("result too large")
        return OPS[type(node.op)](left, right)
    if isinstance(node, ast.Call) and isinstance(node.func, ast.Name) and node.func.id in FUNCS and not node.keywords:
        return FUNCS[node.func.id](*[_eval(a) for a in node.args])
    raise ValueError("only numbers, + - * / // % ** ^, brackets and math functions are allowed")


def _show(value) -> str:
    if isinstance(value, float):
        if value.is_integer() and abs(value) < 1e15:
            return str(int(value))
        return f"{value:.12g}"
    if abs(value) >= 10**MAX_DIGITS:
        raise ValueError("result too large")
    return str(value)


class Tools:
    async def current_datetime(self, timezone: str = HOME_ZONE) -> str:
        """
        Today's date, weekday and the current time. Use it for anything that depends on today (ages, deadlines, "how many days until").
        :param timezone: IANA time zone, e.g. Europe/Zurich (default) or America/New_York
        """
        note = ""
        try:
            zone = ZoneInfo((timezone or HOME_ZONE).strip())
        except (ZoneInfoNotFoundError, ValueError):
            zone, note = ZoneInfo(HOME_ZONE), f" (unknown time zone {timezone!r}, shown for {HOME_ZONE})"
        t = now().astimezone(zone)
        off = t.strftime("%z")
        return f"{t.strftime('%A')}, {t.day} {t.strftime('%B %Y, %H:%M')} ({zone.key}, UTC{off[:3]}:{off[3:]}, ISO week {t.isocalendar()[1]}){note}"

    async def calculate(self, expression: str) -> str:
        """
        Calculate an arithmetic expression exactly. Use it for any arithmetic beyond the trivial instead of calculating in your head.
        :param expression: e.g. 17 * 23, (2 + 3) ^ 2, sqrt(1764), round(100 / 7, 2), factorial(10); functions: sqrt exp log log10 log2 sin cos tan asin acos atan abs round min max floor ceil factorial; constants pi, e
        """
        expression = (expression or "").strip()
        try:
            if len(expression) > MAX_EXPR:
                raise ValueError("expression too long")
            result = _eval(ast.parse(expression.replace("^", "**"), mode="eval"))
            if isinstance(result, bool) or not isinstance(result, (int, float)):
                raise ValueError("not a number")
            return f"{expression} = {_show(result)}"
        except ZeroDivisionError:
            return f"Cannot calculate {expression}: division by zero"
        except (ValueError, TypeError, OverflowError, SyntaxError, RecursionError) as e:
            return f"Cannot calculate {expression}: {e}"
