@project
Feature: Built-In Sample Project Persistence and Portable Archiving
  As a CNC Machinist
  I want built-in sample projects to save cleanly as standalone project files and export as self-contained portable archives
  So that I can customize built-in samples, reopen them in future sessions without missing geometry errors, and share them offline

  @ignore
  Scenario: Saving a built-in sample project with synthetic part and fixture geometry as a standalone project file reloads cleanly
    Given a built-in sample project opened with its built-in part and fixture geometry
    When I save the project file to disk and reload it
    And I validate the project
    Then the reloaded project restores both the part and fixture geometry without missing file errors
    And toolpath generation succeeds on the reloaded sample project

  @ignore
  Scenario: Exporting a built-in sample project as a portable archive packages its geometry files and reloads cleanly after unpacking
    Given a built-in sample project opened with its built-in part and fixture geometry
    When I export the built-in sample project as a portable .chipz bundle and unpack it into a new directory
    Then the unpacked portable .chipz bundle contains concrete geometry files on disk for the part and fixtures
    And opening and validating the unpacked project succeeds cleanly
