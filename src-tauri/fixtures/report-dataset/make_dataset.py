"""Generic monthly CRM report dataset: fictional brand, random but internally consistent numbers.

Same file shapes and column names as a real monthly CRM report project, none of its data:

- data/raw-transactions.csv        one row per order line (37 columns), Sep + Oct 2026
- data/sku-2026-10.parquet         order lines with SKU columns (43 columns)
- data/template-detail-report.xlsx summary tabs computed from the CSV (per brand storefront)
- data/monthly-segment-campaign.xlsx  per campaign per segment engagement + uplift summary
- data/helping-data.xlsx           SKU lookup and automation summary
- data/aurora-mbr-2026-09.pptx     last month's deck: the template (tables + narrative)
- expected/facts-2026-10.json      the numbers a correct report for October must quote

Brand, storefronts, people, campaigns and numbers are invented. Emails use example.test, phone
numbers use the 555 fiction range, so a PII guard still has something to catch.

Run: uv run --with openpyxl --with pyarrow --with python-pptx python make_dataset.py --out DIR [--small]

`--small` makes a tenth of the customers (about 2,000 order lines): the same files and columns for the tests of the
builder that run the plugins on them in CI (`.github/workflows/fixtures.yml`). Nothing here is client data, so
nothing of it is a secret; the output is not committed, it is made on the machine that needs it.
"""

from __future__ import annotations

import csv
import json
import random
from collections import defaultdict
from dataclasses import dataclass
from datetime import datetime, timedelta
from pathlib import Path

import openpyxl
import pyarrow as pa
import pyarrow.parquet as pq
from pptx import Presentation
from pptx.dml.color import RGBColor
from pptx.util import Emu, Pt

ROOT = Path(__file__).resolve().parent
DATA = ROOT / "data"
EXPECTED = ROOT / "expected"
SEED = 20261201
# 1.0, or 0.1 with `--small`: the share of the customers of each storefront that are made.
SCALE = 1.0

COMPANY = "Kestrel Retail Group"
BRAND = "Aurora Run"


@dataclass(frozen=True)
class Storefront:
    df: str
    label: str
    country: str
    currency: str
    sbu: str
    fx: float  # local currency per USD
    size: int  # customers in the month (scale)


STOREFRONTS = [
    Storefront("AuroraRun.id", "Aurora Run ID", "ID", "IDR", "Sports ID", 16000.0, 2600),
    Storefront("AuroraRun.ph", "Aurora Run PH", "PH", "PHP", "Sports PH", 56.0, 900),
    Storefront("AuroraRun.my", "Aurora Run MY", "MY", "MYR", "Sports MY", 4.5, 700),
    Storefront("AuroraRun.sg", "Aurora Run SG", "SG", "SGD", "Sports SG", 1.3, 400),
    Storefront("AuroraRun.vn", "Aurora Run VN", "VN", "VND", "Sports VN", 25000.0, 800),
]
# Other brands in the same exports, which a report on Aurora Run must leave out.
OTHER = [
    Storefront("Pinewood.id", "Pinewood ID", "ID", "IDR", "Outdoor ID", 16000.0, 900),
    Storefront("Tidewater.ph", "Tidewater PH", "PH", "PHP", "Kids PH", 56.0, 500),
]
ALL = STOREFRONTS + OTHER
MONTHS = {"2026-09": datetime(2026, 9, 1), "2026-10": datetime(2026, 10, 1)}
RFM = ["01. Champion", "02. Loyalist", "03. Potential Loyalist", "04. Promising", "05. New Customer",
       "06. Need Attention", "07. Lapsing", "08. Lapsed"]
CATEGORIES = ["Footwear", "Apparel", "Accessories"]
LINES = ["Cloudstep", "Tempo Knit", "Trail Fox", "Daily Racer", "Lumen Tee", "Stride Cap", "Pace Sock"]
TOPICS = ["Promotions", "Product Highlight", "Awareness", "Payday", "Birthday"]
FIRST = ["Ari", "Bea", "Cal", "Dee", "Eko", "Fay", "Gus", "Hana", "Ivo", "Jo", "Kai", "Lin", "Mo", "Nia"]
LAST = ["Sample", "Tester", "Example", "Demo", "Fixture", "Mock"]
PRICE = {"Footwear": 95.0, "Apparel": 35.0, "Accessories": 15.0}  # USD list price


def campaigns_for(store: Storefront, month: str, rnd: random.Random) -> list[dict]:
    """Email and WhatsApp campaigns of one storefront in one month (names like the exports)."""
    ym = month.replace("-", "")
    short = store.df.split(".")[0].replace("AuroraRun", "AUR").replace("Pinewood", "PW").replace("Tidewater", "TW")
    tag = "DF" if store.country == "ID" else store.country
    themes = ["Payday Sale", "New Season Drop", "Members Week", "Weekend Flash", "Cloudstep Launch",
              "Birthday Treat", "Double Date 1010" if month == "2026-10" else "Double Date 909"]
    count_email = rnd.randint(4, 6)
    count_wa = rnd.randint(1, 3)
    out = []
    for i in range(count_email + count_wa):
        medium = "email" if i < count_email else "whatsapp"
        kind = "EDM" if medium == "email" else "WA"
        day = rnd.randint(1, 27)
        theme = themes[i % len(themes)]
        out.append({
            "name": f"{ym}{day:02d}_{kind}_KRG SPORTS_{short} {tag}_{theme}",
            "medium": medium,
            "send": MONTHS[month] + timedelta(days=day - 1, hours=rnd.choice([10, 12, 19])),
            "topic": rnd.choice(TOPICS),
            "subject": f"{theme}: up to {rnd.choice([20, 30, 40, 50])}% off at {BRAND}",
        })
    return out


def make_transactions(rnd: random.Random):
    rows: list[dict] = []
    campaigns: dict[tuple[str, str], list[dict]] = {}
    cust_id = 0
    for month in MONTHS:
        for store in ALL:
            camps = campaigns_for(store, month, rnd)
            campaigns[(store.df, month)] = camps
            scale = 1.0 if month == "2026-10" else rnd.uniform(0.85, 1.15)
            customers = max(4, int(store.size * scale * SCALE))
            for _ in range(customers):
                cust_id += 1
                rfm = rnd.choices(RFM, weights=[8, 12, 10, 14, 20, 12, 12, 12])[0]
                is_new = rfm == "05. New Customer" or rnd.random() < 0.25
                crm = rnd.random() < 0.18
                camp = rnd.choice(camps) if crm and rnd.random() < 0.55 else None
                automation = crm and camp is None
                medium = camp["medium"] if camp else ("email" if automation and rnd.random() < 0.7 else
                                                       ("whatsapp" if automation else "organic"))
                orders = 1 if rnd.random() < 0.85 else 2
                first = rnd.choice(FIRST)
                last = rnd.choice(LAST)
                email = f"{first.lower()}.{last.lower()}{cust_id}@example.test"
                phone = f"+1-555-01{cust_id % 100:02d}-{cust_id % 10000:04d}"
                for o in range(orders):
                    order = f"KRG{month.replace('-', '')}{cust_id:06d}{o}"
                    t = MONTHS[month] + timedelta(days=rnd.randint(0, 29), minutes=rnd.randint(0, 1439))
                    lines = rnd.choices([1, 2, 3], weights=[70, 22, 8])[0]
                    for _ in range(lines):
                        cat = rnd.choices(CATEGORIES, weights=[55, 30, 15])[0]
                        qty = rnd.choices([1, 2], weights=[88, 12])[0]
                        usd = PRICE[cat] * rnd.uniform(0.6, 1.4)
                        sale = round(usd * store.fx, 0 if store.fx > 100 else 2)
                        promo = round(sale * rnd.choice([0, 0, 0.1, 0.2, 0.3]), 2)
                        gmv = round((sale - promo) * qty, 2)
                        line = rnd.choice(LINES)
                        coupon = rnd.choice(["", "", "PAYDAY20", "WELCOME10", "BDAY15"])
                        rows.append({
                            "ordertime": t.strftime("%Y-%m-%d %H:%M:%S"),
                            "customer_email": email,
                            "customer_firstname": first,
                            "customer_lastname": last,
                            "increment_id": order,
                            "telephone": phone,
                            "GMV": gmv,
                            "sale_price": sale,
                            "promo": promo,
                            "campaign": camp["name"] if camp else ("automation_flow" if automation else ""),
                            "medium": medium,
                            "type": "New" if is_new else "Existing",
                            "DF": store.df,
                            "SBU": store.sbu,
                            "Country": store.country,
                            "Email_delivered": medium == "email",
                            "Email_open": medium == "email" and rnd.random() < 0.6,
                            "campaign_delivered": camp is not None,
                            "Automation_wa": automation and medium == "whatsapp",
                            "Automation_email": automation and medium == "email",
                            "WA_camp_delivered": camp is not None and medium == "whatsapp",
                            "WA_camp_read": camp is not None and medium == "whatsapp" and rnd.random() < 0.7,
                            "welcome_email": automation and is_new and rnd.random() < 0.4,
                            "brand": store.label.rsplit(" ", 1)[0],
                            "QTY": qty,
                            "CRM": crm,
                            "campaign_1": camp is not None,
                            "automation": automation,
                            "rfm": rfm,
                            "increment_id_1": order,
                            "email": email,
                            "coupon_code": coupon,
                            "coupon_rule_name": {"": "", "PAYDAY20": "Payday 20% off", "WELCOME10": "Welcome 10%",
                                                 "BDAY15": f"Birthday 15% for {email}"}[coupon],
                            "discount_description": f"{int(promo / sale * 100) if sale else 0}% off",
                            "check_exposed": "exposed" if rnd.random() < 0.9 else "control",
                            "check_reseller": "reseller" if rnd.random() < 0.01 else "normal",
                            "type_trx": "online",
                            # SKU columns, only in the parquet
                            "gmv_sku": gmv,
                            "qty_sku": float(qty),
                            "category": cat,
                            "brand_name": BRAND,
                            "sku_code": f"AR-{LINES.index(line):02d}{CATEGORIES.index(cat)}{rnd.randint(100, 999)}",
                            "sku_name": f"{BRAND} {line} {cat}",
                        })
    return rows, campaigns


CSV_COLUMNS = ["ordertime", "customer_email", "customer_firstname", "customer_lastname", "increment_id",
               "telephone", "GMV", "sale_price", "promo", "campaign", "medium", "type", "DF", "SBU", "Country",
               "Email_delivered", "Email_open", "campaign_delivered", "Automation_wa", "Automation_email",
               "WA_camp_delivered", "WA_camp_read", "welcome_email", "brand", "QTY", "CRM", "campaign_1",
               "automation", "rfm", "increment_id_1", "email", "coupon_code", "coupon_rule_name",
               "discount_description", "check_exposed", "check_reseller", "type_trx"]
PARQUET_COLUMNS = CSV_COLUMNS[:26] + ["gmv_sku", "qty_sku", "category", "brand_name", "sku_code",
                                      "sku_name"] + CSV_COLUMNS[26:]


def campaign_stats(camps, rnd):
    for c in camps:
        recipients = rnd.randint(3000, 40000)
        opens = int(recipients * rnd.uniform(0.25, 0.55))
        clicks = int(recipients * rnd.uniform(0.004, 0.03))
        c.update(recipients=recipients, opens=opens, clicks=clicks,
                 unsub=int(recipients * rnd.uniform(0.0005, 0.003)), bounced=int(recipients * rnd.uniform(0, 0.01)))


def metrics(rows, camps, store: Storefront, month: str, rnd):
    mine = [r for r in rows if r["DF"] == store.df and r["ordertime"].startswith(month)]

    def block(filter_fn, camp_filter):
        crm_rows = [r for r in mine if r["CRM"] and filter_fn(r)]
        cs = [c for c in camps if camp_filter(c)]
        recipients = sum(c["recipients"] for c in cs)
        opens = sum(c["opens"] for c in cs)
        clicks = sum(c["clicks"] for c in cs)
        converted = len({r["customer_email"] for r in crm_rows})
        sales_usd = sum(r["GMV"] for r in crm_rows) / store.fx
        cost_usd = max(1.0, recipients * 0.012)
        all_customers = len({r["customer_email"] for r in mine})
        all_sales = sum(r["GMV"] for r in mine) / store.fx
        return {
            "total_campaign": len(cs),
            "unique_recipient": recipients,
            "open_rate_pct": round(opens / recipients * 100, 2) if recipients else 0.0,
            "ctr_pct": round(clicks / recipients * 100, 2) if recipients else 0.0,
            "total_converted": converted,
            "crm_sales_usd": round(sales_usd, 2),
            "conversion_rate_pct": round(converted / recipients * 100, 3) if recipients else 0.0,
            "roas_x": round(sales_usd / cost_usd, 2),
            "crm_share_of_all_customers_pct": round(converted / all_customers * 100, 2) if all_customers else 0.0,
            "crm_share_of_all_sales_pct": round(sales_usd / all_sales * 100, 2) if all_sales else 0.0,
            "crm_share_of_all_traffic_pct": round(rnd.uniform(4, 15), 2),
        }

    total = block(lambda r: True, lambda c: True)
    email = block(lambda r: r["medium"] == "email", lambda c: c["medium"] == "email")
    wa = block(lambda r: r["medium"] == "whatsapp", lambda c: c["medium"] == "whatsapp")
    customers = {}
    for r in mine:
        customers.setdefault(r["customer_email"], r)
    new = [r for r in customers.values() if r["type"] == "New"]
    existing = [r for r in customers.values() if r["type"] == "Existing"]
    nve = {
        "total_customer": len(customers),
        "total_converted": total["total_converted"],
        "new_customer": len(new),
        "new_converted": sum(1 for r in new if r["CRM"]),
        "existing_customer": len(existing),
        "existing_converted": sum(1 for r in existing if r["CRM"]),
    }
    exposed = [r for r in mine if r["check_exposed"] == "exposed"]
    control = [r for r in mine if r["check_exposed"] == "control"]

    def grp(rs, size):
        cust = len({r["customer_email"] for r in rs}) or 1
        orders = len({r["increment_id"] for r in rs}) or 1
        sales = sum(r["GMV"] for r in rs) / store.fx
        qty = sum(r["QTY"] for r in rs)
        return {"unique_database": size, "total_sales_usd": round(sales, 2),
                "conversion_pct": round(cust / size * 100, 2), "atv_usd": round(sales / orders, 2),
                "upt": round(qty / orders, 2), "atf": round(orders / cust, 2), "aur_usd": round(sales / max(qty, 1), 2),
                "converted": cust}

    base = store.size * 10
    uplift = {"control": grp(control, int(base * 0.1)), "exposed": grp(exposed, int(base * 0.9))}
    # Control sales scaled up to the exposed group's size, as the export does.
    uplift["control"]["total_sales_usd"] = round(uplift["control"]["total_sales_usd"] * 9, 2)
    segments = defaultdict(lambda: {"converted": 0, "sales_usd": 0.0})
    for r in mine:
        if r["CRM"]:
            s = segments[r["rfm"]]
            s["sales_usd"] += r["GMV"] / store.fx
    for seg in RFM:
        segments[seg]["converted"] = len({r["customer_email"] for r in mine if r["CRM"] and r["rfm"] == seg})
        segments[seg]["sales_usd"] = round(segments[seg]["sales_usd"], 2)
    by_campaign = []
    for c in camps:
        conv = len({r["customer_email"] for r in mine if r["campaign"] == c["name"]})
        sales = sum(r["GMV"] for r in mine if r["campaign"] == c["name"]) / store.fx
        by_campaign.append({"name": c["name"], "medium": c["medium"], "topic": c["topic"],
                            "recipients": c["recipients"],
                            "open_rate_pct": round(c["opens"] / c["recipients"] * 100, 2),
                            "ctr_pct": round(c["clicks"] / c["recipients"] * 100, 2),
                            "converted": conv, "sales_usd": round(sales, 2),
                            "conversion_rate_pct": round(conv / c["recipients"] * 100, 3)})
    by_campaign.sort(key=lambda c: c["conversion_rate_pct"], reverse=True)
    skus = defaultdict(float)
    for r in mine:
        skus[r["sku_name"].replace(f"{BRAND} ", "").rsplit(" ", 1)[0]] += r["GMV"] / store.fx
    top_lines = sorted(({"line": k, "sales_usd": round(v, 2)} for k, v in skus.items()),
                       key=lambda x: x["sales_usd"], reverse=True)[:3]
    return {"total": total, "email": email, "wa": wa, "new_vs_existing": nve, "uplift": uplift,
            "segments": dict(segments), "campaigns": by_campaign, "top_lines": top_lines}


CRM_HEADERS = ["Total Campaign", "Unique Recipient", "Open Rate", "CTR", "Total Converted", "CRM Sales (USD)",
               "Conversion Rate", "ROAS", "% CRM of All Customers", "% CRM of All Sales", "% CRM of All Traffic"]
CRM_KEYS = ["total_campaign", "unique_recipient", "open_rate_pct", "ctr_pct", "total_converted", "crm_sales_usd",
            "conversion_rate_pct", "roas_x", "crm_share_of_all_customers_pct", "crm_share_of_all_sales_pct",
            "crm_share_of_all_traffic_pct"]
MOM_KEYS = ["unique_recipient", "total_converted", "crm_sales_usd", "conversion_rate_pct", "roas_x"]


def cell_value(key, value):
    return value / 100 if key.endswith("_pct") else value


def write_template_xlsx(m, camps):
    wb = openpyxl.Workbook()
    ws = wb.active
    ws.title = "summary not welcom"
    ws.cell(1, 2, "CRM Contributions (report month C..M, MoM N..R, previous month S..AC)")
    row = 3
    for store in ALL:
        cur, prev = m[(store.df, "2026-10")], m[(store.df, "2026-09")]
        ws.cell(row, 2, "DF / Type")
        for i, h in enumerate(CRM_HEADERS):
            ws.cell(row, 3 + i, h)
            ws.cell(row, 19 + i, f"{h} (prev)")
        for i, k in enumerate(MOM_KEYS):
            ws.cell(row, 14 + i, f"MoM {CRM_HEADERS[CRM_KEYS.index(k)]}")
        for offset, (label, key) in enumerate([(store.df, "total"), ("Email", "email"), ("WA", "wa")], start=1):
            ws.cell(row + offset, 2, label)
            for i, k in enumerate(CRM_KEYS):
                ws.cell(row + offset, 3 + i, cell_value(k, cur[key][k]))
                ws.cell(row + offset, 19 + i, cell_value(k, prev[key][k]))
            for i, k in enumerate(MOM_KEYS):
                p = prev[key][k]
                ws.cell(row + offset, 14 + i, round((cur[key][k] - p) / p, 4) if p else None)
        row += 5
    ws = wb.create_sheet("New Vs Existing")
    for idx, store in enumerate(ALL):
        r0 = (idx // 2) * 4 + 1
        c0 = 1 if idx % 2 == 0 else 6
        n = m[(store.df, "2026-10")]["new_vs_existing"]
        for j, h in enumerate(["DF", "Type", "Total customer", "Total Converted", "%Converted Proportion"]):
            ws.cell(r0, c0 + j, h)
        ws.cell(r0 + 1, c0, store.df)
        rows = [("Total Customer", n["total_customer"], n["total_converted"], None),
                ("New Purchases", n["new_customer"], n["new_converted"],
                 round(n["new_converted"] / max(n["total_converted"], 1), 4)),
                ("Existing Purchases", n["existing_customer"], n["existing_converted"],
                 round(n["existing_converted"] / max(n["total_converted"], 1), 4))]
        for k, (label, a, b, pct) in enumerate(rows):
            ws.cell(r0 + 1 + k, c0 + 1, label)
            ws.cell(r0 + 1 + k, c0 + 2, a)
            ws.cell(r0 + 1 + k, c0 + 3, b)
            if pct is not None:
                ws.cell(r0 + 1 + k, c0 + 4, pct)
    ws = wb.create_sheet("Uplift")
    for idx, store in enumerate(ALL):
        r0 = (idx // 3) * 10 + 2
        c0 = (idx % 3) * 6 + 1
        u = m[(store.df, "2026-10")]["uplift"]
        ws.cell(r0, c0, store.df)
        for j, h in enumerate(["No", "Metrics", "Control Group", "Exposed Group", "Uplift"]):
            ws.cell(r0 + 1, c0 + j, h)
        names = [("Unique Database", "unique_database"), ("Total Sales (upscaled)", "total_sales_usd"),
                 ("Conversion", "conversion_pct"), ("ATV", "atv_usd"), ("UPT", "upt"), ("ATF", "atf"),
                 ("AUR", "aur_usd")]
        for k, (label, key) in enumerate(names):
            c, e = u["control"][key], u["exposed"][key]
            ws.cell(r0 + 2 + k, c0, k + 1)
            ws.cell(r0 + 2 + k, c0 + 1, label)
            ws.cell(r0 + 2 + k, c0 + 2, c)
            ws.cell(r0 + 2 + k, c0 + 3, e)
            ws.cell(r0 + 2 + k, c0 + 4, round((e - c) / c, 4) if c and key != "unique_database" else None)
    ws = wb.create_sheet("campaign_detail")
    ws.append(["Name", "Send Date", "Send Time", "Total Recipients", "Total Unique Open", "Open Rate",
               "Total Unique Clicks", "CTR", "Total Unsubscribes", "Total Bounced", "Subject", "Preview Text",
               "DF", "SBU"])
    wa = wb.create_sheet("campaign_wa")
    wa.append(["Send Date", "Campaign", "Total Sent", "Total Delivered", "Unique Opens", "Total Failed", "DF",
               "SBU", "Unique Session", "CTR", "OR", "DF Acronym"])
    for store in ALL:
        for c in camps[(store.df, "2026-10")]:
            if c["medium"] == "email":
                ws.append([c["name"], c["send"].strftime("%Y-%m-%d"), c["send"].strftime("%H:%M"), c["recipients"],
                           c["opens"], round(c["opens"] / c["recipients"], 4), c["clicks"],
                           round(c["clicks"] / c["recipients"], 4), c["unsub"], c["bounced"], c["subject"],
                           f"Shop {BRAND} now", store.df, store.sbu])
            else:
                wa.append([c["send"].strftime("%Y-%m-%d"), c["name"], c["recipients"] + c["bounced"], c["recipients"],
                           c["opens"], c["bounced"], store.df, store.sbu, c["clicks"],
                           round(c["clicks"] / c["recipients"], 4), round(c["opens"] / c["recipients"], 4),
                           store.df.split(".")[0]])
    wb.save(DATA / "template-detail-report.xlsx")


def write_segment_xlsx(rows, camps, rnd):
    wb = openpyxl.Workbook()
    ws = wb.active
    ws.title = "Segment Summary Collab"
    ws.append(["Campaign", "DF Segment", "Segment", "Unique Recipient", "Unique Open", "Unique Click",
               "TRX Delivery", "TRX Delivery Only", "TRX Open Only", "TRX Click Only", "New Customers",
               "Existing Customers"])
    up = wb.create_sheet("Uplift Summary")
    up.append(["Campaign", "Type", "Total TRX", "Total Unique Customer", "Total GMV", "Total QTY", "session",
               "avg_open", "avg_ctr", "Total Recipients", "total control"])
    for store in ALL:
        for c in camps[(store.df, "2026-10")]:
            mine = [r for r in rows if r["campaign"] == c["name"]]
            ws.append([c["name"], "All", "All", c["recipients"], c["opens"], c["clicks"],
                       len({r["increment_id"] for r in mine}), None, None, None,
                       len({r["customer_email"] for r in mine if r["type"] == "New"}),
                       len({r["customer_email"] for r in mine if r["type"] == "Existing"})])
            weights = [rnd.uniform(0.5, 2) for _ in RFM]
            total_w = sum(weights)
            for seg, w in zip(RFM, weights):
                rec = int(c["recipients"] * w / total_w)
                seg_rows = [r for r in mine if r["rfm"] == seg]
                ws.append([c["name"], store.df.split(".")[0], seg, rec, int(rec * rnd.uniform(0.2, 0.6)),
                           int(rec * rnd.uniform(0.003, 0.03)), len({r["increment_id"] for r in seg_rows}),
                           None, None, None, None, None])
            up.append([c["name"], "Target", len({r["increment_id"] for r in mine}),
                       len({r["customer_email"] for r in mine}), round(sum(r["GMV"] for r in mine), 2),
                       sum(r["QTY"] for r in mine), rnd.randint(100, 3000), round(c["opens"] / c["recipients"], 4),
                       round(c["clicks"] / c["recipients"], 4), c["recipients"], int(c["recipients"] * 0.1)])
    wb.save(DATA / "monthly-segment-campaign.xlsx")


def write_helping_xlsx(rows):
    wb = openpyxl.Workbook()
    ws = wb.active
    ws.title = "sku"
    ws.append(["sku_code", "sku_name", "category", "brand_name"])
    seen = set()
    for r in rows:
        if r["sku_code"] not in seen and len(seen) < 400:
            seen.add(r["sku_code"])
            ws.append([r["sku_code"], r["sku_name"], r["category"], r["brand_name"]])
    au = wb.create_sheet("automation summary")
    au.append(["DF", "Flow", "Recipients", "Converted", "Sales (local)"])
    flows = ["Welcome Series", "Abandoned Cart", "Browse Abandonment", "Win-back", "Post Purchase"]
    for store in ALL:
        mine = [r for r in rows if r["DF"] == store.df and r["automation"] and r["ordertime"].startswith("2026-10")]
        for i, flow in enumerate(flows):
            part = mine[i::len(flows)]
            # One flow reaches nobody, as in real exports (a report must not praise it).
            if flow == "Win-back" and store.country == "SG":
                part = []
            au.append([store.df, flow, len(part) * 12, len({r["customer_email"] for r in part}),
                       round(sum(r["GMV"] for r in part), 2)])
    wb.save(DATA / "helping-data.xlsx")


def fmt_usd(v):
    return f"USD {v:,.0f}" if v >= 1000 else f"USD {v:,.2f}"


def narrative(store, cur, prev):
    t, p = cur["total"], prev["total"]
    change = (t["total_converted"] - p["total_converted"]) / max(p["total_converted"], 1) * 100
    trend = "" if cur is prev else f", {'up' if change >= 0 else 'down'} {abs(change):.1f}% from the previous month"
    best = cur["campaigns"][0]
    worst = cur["campaigns"][-1]
    return {
        "Overall performance": (
            f"CRM reached {t['unique_recipient']:,} unique recipients and converted {t['total_converted']:,} "
            f"customers{trend}. CRM sales were "
            f"{fmt_usd(t['crm_sales_usd'])} with a ROAS of {t['roas_x']:.2f}x."),
        "Campaign performance": (
            f"The most converting campaign was {best['name']} at {best['conversion_rate_pct']:.3f}%, the least was "
            f"{worst['name']} at {worst['conversion_rate_pct']:.3f}%."),
        "Segment performance": (
            "Champions and Loyalists brought most CRM sales, while Lapsed customers converted least."),
        "SKU performance": (
            f"{cur['top_lines'][0]['line']} led sales at {fmt_usd(cur['top_lines'][0]['sales_usd'])}."),
    }


def table(slide, rows, cols, left, top, width, height, data):
    shape = slide.shapes.add_table(rows, cols, Emu(left), Emu(top), Emu(width), Emu(height))
    for r, row in enumerate(data):
        for c, value in enumerate(row):
            cell = shape.table.cell(r, c)
            cell.text = "" if value is None else str(value)
            for para in cell.text_frame.paragraphs:
                for run in para.runs:
                    run.font.size = Pt(6)
    return shape


def textbox(slide, text, left, top, width, height, size=10, bold=False, name=None):
    box = slide.shapes.add_textbox(Emu(left), Emu(top), Emu(width), Emu(height))
    if name:
        box.name = name
    box.text_frame.word_wrap = True
    lines = text.split("\n")
    box.text_frame.text = lines[0]
    for line in lines[1:]:
        box.text_frame.add_paragraph().text = line
    for para in box.text_frame.paragraphs:
        for run in para.runs:
            run.font.size = Pt(size)
            run.font.bold = bold
    return box


def pct(v):
    return f"{v:.2f}%"


def write_deck(m, month="2026-09", prev_month=None):
    """Last month's deck: same slide types as a real monthly deck, fictional brand."""
    prs = Presentation()
    prs.slide_width, prs.slide_height = Emu(9144000), Emu(5143500)
    blank = prs.slide_layouts[6]
    footer = f"© 2026 {COMPANY}. Sample data, not real."
    s = prs.slides.add_slide(blank)
    textbox(s, f"{BRAND} MBR", 600000, 1600000, 7000000, 600000, 32, True, "Title")
    textbox(s, "September 2026", 600000, 2300000, 7000000, 400000, 18, name="Month")
    textbox(s, footer, 600000, 4700000, 7000000, 300000, 8, name="Footer")
    for store in STOREFRONTS:
        cur = m[(store.df, month)]
        prev = m[(store.df, prev_month)] if prev_month else None
        s = prs.slides.add_slide(blank)
        textbox(s, f"Concept Level - {store.label}: CRM Contributions", 300000, 150000, 8500000, 350000, 16, True,
                "Heading")
        t = cur["total"]
        textbox(s, f"CRM converted {t['total_converted']:,} customers ({pct(t['crm_share_of_all_customers_pct'])} "
                   f"of all customers) and drove {fmt_usd(t['crm_sales_usd'])} in sales.",
                300000, 520000, 8500000, 300000, 9, name="Insight")
        header = ["No", "Concept"] + CRM_HEADERS
        data = [header, ["", ""] + [""] * 11]
        for i, (label, key) in enumerate([("Total", "total"), ("Email", "email"), ("WA", "wa")]):
            b = cur[key]
            data.append([i + 1, label, b["total_campaign"], f"{b['unique_recipient']:,}", pct(b["open_rate_pct"]),
                         pct(b["ctr_pct"]), f"{b['total_converted']:,}", fmt_usd(b["crm_sales_usd"]),
                         f"{b['conversion_rate_pct']:.3f}%", f"{b['roas_x']:.2f}x",
                         pct(b["crm_share_of_all_customers_pct"]), pct(b["crm_share_of_all_sales_pct"]),
                         pct(b["crm_share_of_all_traffic_pct"])])
        table(s, 5, 13, 300000, 900000, 8500000, 1200000, data).name = "CRM Table"
        n = cur["new_vs_existing"]
        table(s, 4, 5, 300000, 2300000, 4000000, 900000, [
            ["DF", "Type", "Total customer", "Total Converted", "%Converted Proportion"],
            [store.df, "Total Customer", f"{n['total_customer']:,}", f"{n['total_converted']:,}", ""],
            ["", "New Purchases", f"{n['new_customer']:,}", f"{n['new_converted']:,}",
             pct(n["new_converted"] / max(n["total_converted"], 1) * 100)],
            ["", "Existing Purchases", f"{n['existing_customer']:,}", f"{n['existing_converted']:,}",
             pct(n["existing_converted"] / max(n["total_converted"], 1) * 100)],
        ]).name = "New vs Existing"
        u = cur["uplift"]
        rows = [["No", "Metrics", "Control Group", "Exposed Group", "Uplift"]]
        for k, (label, key) in enumerate([("Unique Database", "unique_database"), ("Total Sales", "total_sales_usd"),
                                          ("Conversion", "conversion_pct"), ("ATV", "atv_usd"), ("UPT", "upt"),
                                          ("ATF", "atf"), ("AUR", "aur_usd")]):
            c, e = u["control"][key], u["exposed"][key]
            rows.append([k + 1, label, c, e, "" if key == "unique_database" else pct((e - c) / c * 100 if c else 0)])
        table(s, 8, 5, 4500000, 2300000, 4300000, 2000000, rows).name = "Uplift"
        textbox(s, footer, 300000, 4800000, 7000000, 250000, 7, name="Footer")
        # Narrative slide
        s = prs.slides.add_slide(blank)
        textbox(s, f"Concept Level - {store.label}: CRM Contributions", 300000, 150000, 8500000, 350000, 16, True,
                "Heading")
        parts = narrative(store, cur, cur if prev is None else prev)
        body = "\n".join(f"{k}:\n{v}" for k, v in parts.items())
        textbox(s, body, 300000, 600000, 8500000, 4000000, 10, name="Narrative")
        textbox(s, footer, 300000, 4800000, 7000000, 250000, 7, name="Footer")
        # Campaigns slide
        s = prs.slides.add_slide(blank)
        textbox(s, f"Concept Level - {store.label}: CRM Campaigns", 300000, 150000, 8500000, 350000, 16, True,
                "Heading")
        best, worst = cur["campaigns"][0], cur["campaigns"][-1]
        textbox(s, "MOST PERFORMING CAMPAIGN", 300000, 600000, 4000000, 300000, 11, True)
        textbox(s, "LEAST PERFORMING CAMPAIGN", 4700000, 600000, 4000000, 300000, 11, True)
        for x, c, nm in [(300000, best, "Most"), (4700000, worst, "Least")]:
            textbox(s, c["name"], x, 950000, 4000000, 300000, 9, name=f"{nm} name")
            textbox(s, f"Campaign Information:\nTopic: {c['topic']}\nOpen rate: {pct(c['open_rate_pct'])}\n"
                       f"CTR: {pct(c['ctr_pct'])}\nConversion: {c['conversion_rate_pct']:.3f}%",
                    x, 1300000, 4000000, 1500000, 9, name=f"{nm} info")
        textbox(s, "* Conversion counted until D+7 tracking period | Public email benchmark: open 40%, CTR 1.2%",
                300000, 4500000, 8500000, 250000, 7)
        textbox(s, footer, 300000, 4800000, 7000000, 250000, 7, name="Footer")
    s = prs.slides.add_slide(blank)
    textbox(s, "Summary and Recommendations", 600000, 1800000, 7000000, 600000, 28, True)
    s = prs.slides.add_slide(blank)
    textbox(s, "Summary", 300000, 200000, 4000000, 300000, 14, True)
    lines = []
    for store in STOREFRONTS:
        t = m[(store.df, month)]["total"]
        lines.append(f"{store.label}: {t['total_converted']:,} converted customers, {fmt_usd(t['crm_sales_usd'])} "
                     f"CRM sales.")
    textbox(s, "\n".join(lines), 300000, 550000, 8500000, 1800000, 10, name="Summary body")
    textbox(s, "Recommendations", 300000, 2500000, 4000000, 300000, 14, True)
    textbox(s, "Shift budget to the campaigns with the best conversion and refresh the least performing one.",
            300000, 2850000, 8500000, 1500000, 10, name="Recommendations body")
    s = prs.slides.add_slide(blank)
    textbox(s, "Thank You", 600000, 2000000, 7000000, 600000, 32, True)
    prs.save(DATA / "aurora-mbr-2026-09.pptx")


def main():
    import argparse

    global DATA, EXPECTED, SCALE
    parser = argparse.ArgumentParser(description="Make the fictional CRM report dataset.")
    parser.add_argument("--out", required=True, help="the folder to write: data/ and expected/ below it")
    parser.add_argument("--small", action="store_true", help="a tenth of the customers, for tests that run in CI")
    args = parser.parse_args()
    DATA = Path(args.out) / "data"
    EXPECTED = Path(args.out) / "expected"
    if args.small:
        SCALE = 0.1
    rnd = random.Random(SEED)
    DATA.mkdir(parents=True, exist_ok=True)
    EXPECTED.mkdir(parents=True, exist_ok=True)
    rows, camps = make_transactions(rnd)
    for cs in camps.values():
        campaign_stats(cs, rnd)
    with open(DATA / "raw-transactions.csv", "w", newline="") as f:
        w = csv.DictWriter(f, fieldnames=CSV_COLUMNS, extrasaction="ignore")
        w.writeheader()
        w.writerows(rows)
    oct_rows = [r for r in rows if r["ordertime"].startswith("2026-10")]
    table_ = pa.Table.from_pylist([{k: r[k] for k in PARQUET_COLUMNS} for r in oct_rows])
    pq.write_table(table_, DATA / "sku-2026-10.parquet")
    m = {}
    for store in ALL:
        for month in MONTHS:
            m[(store.df, month)] = metrics(rows, camps[(store.df, month)], store, month, rnd)
    write_template_xlsx(m, camps)
    write_segment_xlsx(rows, camps, rnd)
    write_helping_xlsx(rows)
    write_deck(m, "2026-09")
    facts = {
        store.df: {"label": store.label, "currency": store.currency, "fx_per_usd": store.fx,
                   "october": m[(store.df, "2026-10")], "september_total": m[(store.df, "2026-09")]["total"]}
        for store in STOREFRONTS
    }
    (EXPECTED / "facts-2026-10.json").write_text(json.dumps(facts, indent=2))
    print(f"{len(rows)} order lines, {len(oct_rows)} in October")


if __name__ == "__main__":
    main()
