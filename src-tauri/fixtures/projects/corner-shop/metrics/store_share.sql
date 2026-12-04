-- Each store's share of the month's sales (a metric a reviewer reads as a file).
SELECT
  s.store,
  st.region,
  sum(s.amount) AS total,
  round(100.0 * sum(s.amount) / sum(sum(s.amount)) OVER (), 1) AS share_percent
FROM sales s
JOIN stores st ON st.store = s.store
WHERE s.month = $month
GROUP BY s.store, st.region
ORDER BY total DESC
