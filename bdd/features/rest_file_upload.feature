@bdd_rest-serialization
Feature: REST multipart and raw binary file uploads
  Multipart forms and raw byte uploads preserve binary payloads, repeated parts,
  scalars, enums, and JSON metadata consistently across targets.

  Scenario Outline: Multipart and raw binary uploads work across every generated client and server
    Given a REST IDL file "bdd/features/data/rest_file_upload.idl"
    When I generate <language> code for the IDL
    Then the generated <language> code should be valid
    And I can run the generated <language> server using boilerplate
    And I can run hurl tests against the server
    And every Hurl response matches its generated OpenAPI contract
    And generated clients use the same "rest_file_upload" wire contract

    Examples:
      | language |
      | rust     |
      | go       |
      | ts       |
