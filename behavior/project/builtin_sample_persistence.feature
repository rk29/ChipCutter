@project
Feature: Built-In Sample Project Persistence and Portable Archiving
  As a CNC Machinist
  I want built-in sample projects to save as standalone project files and export as self-contained portable archives
  So that I can customize built-in samples, reopen them in future sessions without missing geometry errors, and share them offline

  Scenario: Saving a built-in sample project with synthetic part and fixture geometry reloads with zero validation errors
    Given a built-in sample project with synthetic part and fixture geometry
    When I save the project file to disk and reload it
    And I validate the project
    Then the reloaded project restores both the part and fixture geometry without missing file errors
    And project validation reports zero-errors

  Scenario: Generating toolpaths on a reloaded built-in sample project produces valid toolpaths
    Given a reloaded built-in sample project with synthetic part and fixture geometry
    When I generate toolpaths for the setup
    Then every setup operation produces a valid toolpath

  Scenario: Exporting a built-in sample project as a portable archive packages its geometry files and reloads after unpacking
    Given a built-in sample project with synthetic part and fixture geometry
    When I pack the project into a portable .chipz bundle and unpack it into a new directory
    And I validate the project
    Then the unpacked portable .chipz bundle contains concrete geometry files on disk for the part and fixtures
    And project validation reports zero-errors
