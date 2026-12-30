WITH RECURSIVE
params AS (
    SELECT DATE('2026-12-01') AS from_date,
           DATE('2026-12-29') AS to_date          -- exclusive
),
calendar AS (
    SELECT from_date AS report_date FROM params
    UNION ALL
    SELECT c.report_date + INTERVAL 1 DAY
    FROM calendar c CROSS JOIN params p
    WHERE c.report_date + INTERVAL 1 DAY < p.to_date
),
ticket_rows AS (
    SELECT
        tk.attraction_id,
        tk.final_price,
        DATE(CONVERT_TZ(tk.created_at, @@session.time_zone, '+07:00')) AS report_date,
        UPPER(TRIM(tk.status)) IN ('PURCHASE','USE')     AS is_sale,
        UPPER(TRIM(tk.status)) = 'CANCEL'                AS is_cancel,
        (tk.is_foreigner = 0 OR tk.is_foreigner IS NULL) AS is_local,
        (tk.is_foreigner = 1)                            AS is_foreign
    FROM tickets tk
    CROSS JOIN params p
    WHERE tk.attraction_id IN ('chammuseum','hophrakeo','kaengyui','laomuseum','jars1','newvatphou','xiengmuseum')
      AND tk.created_at >= CONVERT_TZ(TIMESTAMP(p.from_date), '+07:00', @@session.time_zone)
      AND tk.created_at <  CONVERT_TZ(TIMESTAMP(p.to_date),   '+07:00', @@session.time_zone)
),
daily AS (
    SELECT
        attraction_id,
        report_date,
        SUM(is_sale AND is_local)                          AS local_ticket_count,
        SUM(IF(is_sale AND is_local, final_price, 0))      AS local_amount,
        SUM(is_sale AND is_foreign)                        AS foreigner_ticket_count,
        SUM(IF(is_sale AND is_foreign, final_price, 0))    AS foreigner_amount,
        SUM(is_sale)                                       AS total_sale_ticket_count,
        SUM(IF(is_sale, final_price, 0))                   AS total_sale_amount,
        SUM(is_cancel)                                     AS total_cancel_ticket_count,
        SUM(IF(is_cancel, final_price, 0))                 AS total_cancel_amount
    FROM ticket_rows
    GROUP BY attraction_id, report_date
)
SELECT
    c.report_date,
    a.id        AS attraction_id,
    a.name_eng  AS attraction_name_eng,
    a.name_lao  AS attraction_name_lao,
    COALESCE(d.local_ticket_count, 0)        AS local_ticket_count,
    COALESCE(d.local_amount, 0)              AS local_amount,
    COALESCE(d.foreigner_ticket_count, 0)    AS foreigner_ticket_count,
    COALESCE(d.foreigner_amount, 0)          AS foreigner_amount,
    COALESCE(d.total_sale_ticket_count, 0)   AS total_sale_ticket_count,
    COALESCE(d.total_sale_amount, 0)         AS total_sale_amount,
    COALESCE(d.total_cancel_ticket_count, 0) AS total_cancel_ticket_count,
    COALESCE(d.total_cancel_amount, 0)       AS total_cancel_amount
FROM attractions a
CROSS JOIN calendar c
LEFT JOIN daily d
       ON d.attraction_id = a.id
      AND d.report_date   = c.report_date
WHERE a.id IN ('chammuseum','hophrakeo','kaengyui','laomuseum','jars1','newvatphou','xiengmuseum')
  AND a.deleted_at IS NULL
ORDER BY c.report_date, a.id;
