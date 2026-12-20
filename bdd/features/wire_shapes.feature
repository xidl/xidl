@bdd_rest-serialization
Feature: Internally tagged unions and closed structs
  Scenario: A case is validated together with its tag and promoted fields
    When I generate OpenAPI for the tagged union
    Then OpenAPI accepts only the valid tagged samples
    And OpenAPI rejects a case field that shadows the tag
