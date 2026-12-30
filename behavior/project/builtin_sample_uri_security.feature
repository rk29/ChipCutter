@project @security @persistence
Feature: Built-In Sample URI Validation and Security Rejections
  As a CNC Machinist
  I want project files referencing malformed, path-traversal, multi-segment, or unregistered built-in sample URIs to be rejected during model loading
  So that tampered project manifests cannot escape the allowlisted built-in asset catalog

  Scenario Outline: Opening a project referencing a <fault> built-in sample URI is rejected with zero loaded models
    Given a project file on disk referencing a <fault> built-in sample URI
    When I attempt to load the built-in sample URI project
    Then loading the built-in sample URI project rejects with a <fault> error
    And the rejected built-in sample URI project has zero loaded models

    Examples:
      | fault                           |
      | malformed-builtin-uri           |
      | path-traversal-builtin-uri      |
      | multi-slash-builtin-uri         |
      | unregistered-builtin-sample-uri |
