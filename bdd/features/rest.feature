Feature: REST API Generation and Communication
  As a developer
  I want to generate REST API code with various features and ensure they work
  So that I can build robust microservices

  @bdd_jsonrpc-and-rest-core
  Scenario Outline: Basic REST Communication
    Given a REST IDL file "bdd/features/data/complex_rest.idl"
    When I generate <lang> code for the IDL
    Then the generated <lang> code should be valid
    And I can run the generated <lang> server and client
    And the client can create a user with name "Alice" and id 1
    And the client can get the user with id 1 and see name "Alice"

    Examples:
      | lang |
      | rust |
      | go   |
      | ts   |
      | nextjs |

  @bdd_jsonrpc-and-rest-core
  Scenario Outline: REST with Unions and Attributes
    Given a REST IDL file "bdd/features/data/all_scenarios.idl"
    When I generate <lang> code for the IDL
    Then the generated <lang> code should be valid
    And I can run the generated <lang> server and client
    And the client can create an item with name "Test" and payload message "Hello Union"

    Examples:
      | lang |
      | rust |
      | go   |
      | ts   |

  @bdd_jsonrpc-and-rest-core
  Scenario Outline: REST Attributes
    Given a REST IDL file "bdd/features/data/all_scenarios.idl"
    When I generate <lang> code for the IDL
    Then the generated <lang> code should be valid
    And I can run the generated <lang> server and client
    And the client can set and get the "system_status" attribute to "ACTIVE"

    Examples:
      | lang |
      | rust |
      | go   |
      | ts   |

  @bdd_jsonrpc-and-rest-core
  Scenario Outline: REST Streaming
    Given a REST IDL file "bdd/features/data/streaming.idl"
    When I generate <lang> code for the IDL
    Then the generated <lang> code should be valid
    And I can run the generated <lang> server and client
    And the client can receive 5 ticks from the stream

    Examples:
      | lang |
      | rust |
      | go   |
      | ts   |

  @bdd_rest-media-and-any
  Scenario Outline: REST Form-urlencoded
    Given a REST IDL file "bdd/features/data/media_types.idl"
    When I generate <lang> code for the IDL
    Then the generated <lang> code should be valid
    And I can run the generated <lang> server and client
    And the client can submit a form with name "Alice" and age 30

    Examples:
      | lang |
      | rust |
      | go   |
      | ts   |

  @bdd_rest-media-and-any
  Scenario: TypeScript REST Schema Imports
    Given a REST IDL file "bdd/features/data/complex_rest.idl"
    When I generate ts code for the IDL
    Then the generated ts code should be valid
    And the generated ts iface zod file should import the model schemas

  @bdd_rest-media-and-any
  Scenario: TypeScript fixed-array validators preserve shelf and bin dimensions
    Given a REST IDL file "bdd/features/data/wire_contract.idl"
    When I generate ts code for the IDL
    Then the generated ts code should be valid
    And I can run the generated ts server using boilerplate
    And the generated fixed-array validators accept only the declared stock grid

  @bdd_rest-media-and-any
  Scenario: TypeScript recursive type schemas compile and load lazily
    Given a REST IDL file "bdd/features/data/recursive.idl"
    When I generate ts code for the IDL
    Then the generated ts code should be valid
    And the generated ts recursive zod schema should load and parse at runtime

  @bdd_rest-media-and-any
  Scenario: TypeScript module-scoped types compile and load across generated files
    Given a REST IDL file "bdd/features/data/module_scope.idl"
    When I generate ts code for the IDL
    Then the generated ts code should be valid
    And the generated module-scoped zod schemas should load and parse at runtime

  @bdd_rest-media-and-any
  Scenario: TypeScript numeric constraints enforce @range, @min, and @max at runtime
    Given a REST IDL file "bdd/features/data/numeric_bounds.idl"
    When I generate ts code for the IDL
    Then the generated ts code should be valid
    And the generated TypeScript numeric bound validators enforce declared limits

  @bdd_rest-media-and-any
  Scenario Outline: REST Flatten Any and StructWithAny (Issue 171)
    Given a REST IDL file "bdd/features/data/issue_171.idl"
    When I generate <lang> code for the IDL
    Then the generated <lang> code should be valid
    And I can run the generated <lang> server and client
    And the client can send flatten any payload with key "foo" and value "bar"
    And the client can send flatten struct with any field payload with key "foo" and value "bar"

    Examples:
      | lang |
      | rust |
      | go   |
      | ts   |

  Scenario Outline: REST E2E test via Hurl using boilerplate
    Given a REST IDL file "bdd/features/data/<idl>.idl"
    When I generate <lang> code for the IDL
    Then the generated <lang> code should be valid
    And I can run the generated <lang> server using boilerplate
    Then I can run hurl tests against the server

    @bdd_rest-boilerplate-a
    Examples:
      | idl              | lang |
      | complex_rest     | rust |
      | complex_rest     | go   |
      | complex_rest     | ts   |
      | city_rest        | rust |
      | city_rest        | go   |
      | city_rest        | ts   |
    @bdd_rest-boilerplate-b
    Examples:
      | idl              | lang |
      | rest_server      | rust |
      | rest_server      | go   |
      | rest_server      | ts   |
      | byte_stream      | rust |
      | byte_stream      | ts   |
    @bdd_rest-boilerplate-c
    Examples:
      | idl              | lang |
      | rest_media_types | rust |
      | rest_media_types | go   |
      | rest_media_types | ts   |
      | e2e_test         | rust |
      | e2e_test         | go   |
      | e2e_test         | ts   |
      | wire_contract    | rust |
      | wire_contract    | go   |
      | wire_contract    | ts   |
      | body_shape       | rust |
      | body_shape       | ts   |

  @bdd_rest-errors
  Scenario Outline: REST Bad Path - Not Found
    Given a REST IDL file "bdd/features/data/complex_rest.idl"
    When I generate <lang> code for the IDL
    Then the generated <lang> code should be valid
    And I can run the generated <lang> server and client
    Then the client gets a 404 error with msg containing "not found" when requesting GET "/999"

    Examples:
      | lang |
      | rust |
      | go   |
      | ts   |

  @bdd_rest-errors
  Scenario Outline: REST Bad Path - Invalid Parameter
    Given a REST IDL file "bdd/features/data/complex_rest.idl"
    When I generate <lang> code for the IDL
    Then the generated <lang> code should be valid
    And I can run the generated <lang> server and client
    # Rust says "Cannot parse...", Go says "invalid syntax" or similar. Both are 400.
    Then the client gets a 400 error with msg containing "invalid" when requesting GET "/abc"

    Examples:
      | lang |
      | go   |
      | ts   |

  @bdd_rest-errors
  Scenario: REST Bad Path - Invalid Parameter (Rust)
    Given a REST IDL file "bdd/features/data/complex_rest.idl"
    When I generate rust code for the IDL
    Then the generated rust code should be valid
    And I can run the generated rust server and client
    Then the client gets a 400 error with msg containing "cannot parse" when requesting GET "/abc"

  @bdd_rest-errors
  Scenario Outline: REST Bad Path - Not Acceptable
    Given a REST IDL file "bdd/features/data/rest_media_types.idl"
    When I generate <lang> code for the IDL
    Then the generated <lang> code should be valid
    And I can run the generated <lang> server and client
    Then the client gets a 406 error with msg containing "accept" when requesting GET "/v1/msgpack/users/1" with headers
      | name   | value      |
      | Accept | text/plain |

    Examples:
      | lang |
      | rust |
      | go   |
      | ts   |

  @bdd_rest-errors
  Scenario Outline: REST Bad Path - Unsupported Media Type
    Given a REST IDL file "bdd/features/data/rest_media_types.idl"
    When I generate <lang> code for the IDL
    Then the generated <lang> code should be valid
    And I can run the generated <lang> server and client
    Then the client gets a 415 error with msg containing "type" when requesting POST "/v1/forms/profile" with headers
      | name         | value      |
      | Content-Type | text/plain |

    Examples:
      | lang |
      | rust |
      | go   |
      | ts   |

  @bdd_rest-serialization
  Scenario Outline: REST Complex Streaming with Auth
    Given a REST IDL file "bdd/features/data/full_streaming.idl"
    When I generate <lang> code for the IDL
    Then the generated <lang> code should be valid
    And I can run the generated <lang> server and client
    And the client can receive 2 alerts for "pudong" with basic auth
    And the client can upload 2 chunks for asset "a1" with bearer auth and get result containing "a1"

    Examples:
      | lang |
      | go   |
      | ts   |

  @bdd_rest-serialization
  Scenario Outline: REST Msgpack Produces
    Given a REST IDL file "bdd/features/data/rest_media_types.idl"
    When I generate <lang> code for the IDL
    Then the generated <lang> code should be valid
    And I can run the generated <lang> server and client
    And the client can get a msgpack user with id "u123" and see score 95

    Examples:
      | lang |
      | go   |
      | ts   |

  @bdd_rest-serialization
  Scenario Outline: REST Serialization Rules
    Given a REST IDL file "bdd/features/data/serialization.idl"
    When I generate <lang> code for the IDL
    Then the generated <lang> code should be valid
    And I can run the generated <lang> server and client

    When the client requests GET "/string"
    Then the response body should be exactly "hello"

    When the client requests GET "/int"
    Then the response body should be exactly "42"

    When the client requests GET "/bool"
    Then the response body should be exactly "true"

    When the client requests GET "/struct"
    Then the response body should be JSON matching
      """
      { "name": "world" }
      """

    Examples:
      | lang |
      | rust |
      | go   |
      | ts   |

  @bdd_rest-serialization
  Scenario Outline: REST Optional Header and Cookie
    Given a REST IDL file "bdd/features/data/optional_header_cookie.idl"
    When I generate <lang> code for the IDL
    Then the generated <lang> code should be valid
    And I can run the generated <lang> server and client
    And the client can test optional headers and cookies without values
    And the client can test optional headers and cookies with values

    Examples:
      | lang |
      | rust |

  @bdd_rest-errors
  Scenario: Reject REST route segments with parameter affixes
    Given a REST IDL file "bdd/features/data/route_segment_affix.idl"
    When I lint the IDL with protocol "http" and expect failure containing "must occupy a full path segment"
    And I generate go-rest code for the IDL and expect failure containing "must occupy a full path segment"
