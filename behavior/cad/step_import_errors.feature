@cad @step @errors
Feature: STEP Import Error Reporting
  As a CNC Machinist
  I want importing an empty, malformed, or geometry-less STEP file to report a clear load error
  So that I immediately know why a CAD file could not be opened

  Scenario: Importing an empty STEP file fails with a clear load error
    Given an empty STEP file on disk
    When I attempt to import the invalid file
    Then importing the invalid file fails with an actionable error

  Scenario: Importing a malformed or geometry-less STEP file fails with a clear load error
    Given a malformed or geometry-less STEP file on disk
    When I attempt to import the invalid file
    Then importing the invalid file fails with an actionable error
