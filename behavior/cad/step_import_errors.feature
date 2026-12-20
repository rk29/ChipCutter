@cad @step @errors
Feature: STEP Import Error Reporting
  As a CNC Machinist
  I want importing an empty, malformed, or geometry-less STEP file to report a specific load error class
  So that I immediately know why a CAD file could not be opened

  Scenario Outline: Importing an invalid <fixture> fails with <error_class>
    Given an invalid <fixture> on disk
    When I attempt to import the invalid STEP file
    Then importing the invalid STEP file fails with <error_class>

    Examples:
      | fixture             | error_class      |
      | empty-step-file     | empty-input      |
      | malformed-step-file | step-parse-error |
