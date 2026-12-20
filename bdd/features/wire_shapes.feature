@bdd_rest-serialization
Feature: Internally tagged unions and closed structs
  Scenario: A case is validated together with its tag and promoted fields
    When I generate OpenAPI for the tagged union
    Then OpenAPI accepts only the valid tagged samples
    And OpenAPI rejects a case field that shadows the tag

  Scenario: Flattening an imported type preserves its field constraints
    When I generate OpenAPI for flattened imports
    Then OpenAPI applies imported field and extra key rules at the enclosing object

  Scenario: Rust decodes the tagged samples
    When I generate Rust models for the tagged union
    Then Rust applies the tagged field and integer rules

  Scenario: TypeScript decodes the tagged samples
    When I generate TypeScript models for the tagged union
    Then TypeScript applies the tagged field and integer rules

  Scenario: Go decodes the tagged samples
    When I generate Go models for the tagged union
    Then Go applies the tagged field and integer rules
