@bdd_rest-serialization
Feature: Standalone JSON Schema contracts
  Scenario: Each projected schema is valid and its references resolve offline
    When I generate JSON Schema documents for the contract fixtures
    Then every document matches Draft 2020-12 and resolves its references locally

  Scenario: The schema and generated models agree on the same input files
    When I generate a JSON Schema and Rust and TypeScript models for Probe
    Then the schema, Rust and Zod accept only the valid Probe samples
