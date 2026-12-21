# Create user
POST {{base_url}}/
Content-Type: application/json
{
  "id": 1,
  "name": "Alice",
  "roles": ["admin"],
  "rule": {"kind":"pattern","regex":"^a"}
}
HTTP 200
[Asserts]
jsonpath "$.id" == 1
jsonpath "$.name" == "Alice"
jsonpath "$.roles[0]" == "admin"

# Get user
GET {{base_url}}/1
HTTP 200
[Asserts]
jsonpath "$.id" == 1
jsonpath "$.name" == "Alice"
jsonpath "$.roles[0]" == "admin"
jsonpath "$.rule.kind" == "pattern"
jsonpath "$.rule.regex" == "^a"
jsonpath "$.rule.tag" not exists
jsonpath "$.rule.data" not exists

# Get non-existent user
GET {{base_url}}/999
HTTP 404

# List users
GET {{base_url}}/?filter=admin
HTTP 200
[Asserts]
jsonpath "$[0].id" == 1
jsonpath "$[0].name" == "Alice"
jsonpath "$[0].roles[0]" == "admin"

# The upper half of uint32 must survive JSON and path parameters unchanged.
POST {{base_url}}/
Content-Type: application/json
{"id": 2147483648, "name": "Upper half", "roles": ["boundary"]}
HTTP 200
[Asserts]
jsonpath "$.id" == 2147483648

GET {{base_url}}/2147483648
HTTP 200
[Asserts]
jsonpath "$.id" == 2147483648
jsonpath "$.name" == "Upper half"

POST {{base_url}}/
Content-Type: application/json
{"id": 4294967295, "name": "Maximum", "roles": ["boundary"]}
HTTP 200
[Asserts]
jsonpath "$.id" == 4294967295

GET {{base_url}}/4294967295
HTTP 200
[Asserts]
jsonpath "$.id" == 4294967295
jsonpath "$.name" == "Maximum"

# The selected inline case keeps its own wire names.
POST {{base_url}}/
Content-Type: application/json
{"id":2,"name":"Bob","roles":[],"rule":{"kind":"count","max":4}}
HTTP 200
[Asserts]
jsonpath "$.rule.kind" == "count"
jsonpath "$.rule.max" == 4

POST {{base_url}}/
Content-Type: application/json
{"id":3,"name":"Missing","roles":[],"rule":{"regex":"^a"}}
HTTP 400

POST {{base_url}}/
Content-Type: application/json
{"id":3,"name":"Unknown","roles":[],"rule":{"kind":"unknown","regex":"^a"}}
HTTP 400
