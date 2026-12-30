-- Top customers by revenue this year
SELECT c.name,
       c.country,
       c.plan,
       COUNT(o.id)            AS orders,
       ROUND(SUM(o.total), 2) AS revenue
FROM customers c
JOIN orders o ON o.customer_id = c.id
WHERE o.status <> 'refunded'
GROUP BY c.id
ORDER BY revenue DESC
LIMIT 25;