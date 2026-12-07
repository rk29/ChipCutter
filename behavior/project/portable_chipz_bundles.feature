@project @bundle
Feature: Portable Project Bundles
  As a CNC Machinist
  I want to pack and unpack self-contained portable .chipz bundles safely while rejecting corrupted or malicious archives
  So that I can share complete projects across shop computers without losing models, sketches, or custom machine and post profiles

  Scenario: Packing and unpacking a portable project bundle preserves models, sketches, and custom machine or post profiles
    Given a saved project on disk with a CAD model, a sketch, a custom post-processor profile, and a custom machine profile
    When I pack the project into a portable .chipz bundle and unpack it into a new directory
    And I validate the project
    Then the unpacked bundle preserves the CAD model, sketch, custom post-processor profile, and custom machine profile
    And project validation succeeds with zero errors

  Scenario: Unpacking a corrupted or path-traversal portable project bundle is rejected with a clear error
    Given a corrupted portable .chipz bundle and a portable .chipz bundle containing an unsafe path-traversal entry
    When I attempt to unpack the corrupted portable .chipz bundle
    And I attempt to unpack the path-traversal portable .chipz bundle
    Then unpacking the corrupted bundle fails with an archive error
    And unpacking the path-traversal bundle is rejected without writing outside the extraction directory
